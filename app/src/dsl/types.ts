import { type PrintAxis } from "./build";
import { type Frame } from "./frames";
import { type SectionEntry } from "./section";
import { type ReadySeamName } from "./seams";
import { type FaceSelection } from "./selections";
import { Shape } from "./shape";
import { runState } from "./state";

export type Vec3 = { x: number; y: number; z: number };

type Emit = (childIds: number[], visit: (s: Shape) => number) => Record<string, unknown>;

/** Options shared by the boolean operations. */
export interface BoolOptions {
  /**
   * Radius of the rounding applied where the shapes meet. Zero is a hard corner.
   *
   * Worth knowing: a blend pushes the surface outward by up to `blend / 4` near
   * the seam, so blending two shapes with coincident faces makes the part very
   * slightly larger than nominal on those faces.
   */
  blend?: number;
}

/** A cardinal outward normal: `"+x"`, `"-x"`, `"+y"`, `"-y"`, `"+z"`, or `"-z"`. */
export type AxisDirection = "+x" | "-x" | "+y" | "-y" | "+z" | "-z";

/**
 * An oriented direction in a selector: a signed axis (`"+z"`), face word
 * (`"top"`, `"front"`), or a 3D unit vector such as `deck.z` or `[0, -0.208, 0.978]`.
 */
export type DirectionRef =
  | AxisDirection
  | "top"
  | "bottom"
  | "front"
  | "back"
  | "left"
  | "right"
  | [number, number, number];

/**
 * An undirected axis for `parallel`: `"x"`, `"y"`, `"z"`, a signed cardinal
 * axis, or a 3D vector such as `deck.x`.
 */
export type AxisRef = "x" | "y" | "z" | DirectionRef;

/** Exact B-rep surface kind matched by `faces({ surface })`. */
export type SurfaceKind = "plane" | "cylinder" | "cone" | "sphere" | "torus" | "bspline";

/** Coordinate ranges `[min, max]` in mm along X, Y, and/or Z (world, or local with `in`). */
export type AxisBands = Partial<Record<"x" | "y" | "z", [number, number]>>;

/**
 * A composable query over B-rep faces.
 *
 * Filters (`surface`, `facing`, `parallel`, `on`) and set algebra (`any`,
 * `not`) run first; reductions (`band`, `at`, `nearest`) always measure over
 * the surviving faces, in `in`'s coordinate frame when given.
 */
export interface FaceQuery {
  /** Exact surface kind: `"plane"`, `"cylinder"`, `"cone"`, `"sphere"`, `"torus"`, or `"bspline"`. */
  surface?: SurfaceKind;
  /** Outward normal direction: `"+z"`, `"top"`, or a vector such as `deck.z`. */
  facing?: DirectionRef;
  /** Symmetry axis direction for cylindrical, conical, or toroidal faces (`"z"`, `deck.z`). */
  parallel?: AxisRef;
  /** Only faces belonging to these tagged features. */
  on?: string | string[];
  /** Extrema of the surviving faces' centres (scoped to `in` when given). */
  at?: Partial<Record<"x" | "y" | "z", "min" | "max">>;
  /** Keep faces whose centre falls within `[min, max]` mm along an axis (scoped to `in`). */
  band?: AxisBands;
  /** Keep the surviving face(s) nearest to `[x, y, z]` mm (local to `in` when given). */
  nearest?: [number, number, number];
  /** Scope `at`, `band`, `nearest`, and cardinal `facing`/`parallel` into this `Frame`. */
  in?: Frame;
  /** Union (OR) of face sub-queries, e.g. both ends of a tube. */
  any?: FaceQuery[];
  /** Subtract faces matching this sub-query before `band`/`at`/`nearest` run. */
  not?: FaceQuery;
}

/** A query over B-rep faces, resolved anew on every build. */
export type FaceSelector = FaceQuery;

/** Options for `Frame.toward` and `Frame.awayFrom`: lock roll around the aim axis. */
export interface AimOptions {
  /**
   * Reference "up" direction for the frame's `+y` half-plane (`"+z"`, `"top"`,
   * `[x, y, z]`, or `{ frame, axis }`). Defaults to world `+Z`, matching `face()`.
   * Refused when parallel to the aim axis or zero.
   */
  up?: DirectionRef | { frame: Frame; axis: AxisDirection };
}

/** Options for `Shape.mate` and `Group.mate`: standoff gap, axial twist, and flush coplanar alignment. */
export interface MateOptions {
  /** Separation along `target.z` in mm (positive moves away from `target`). Defaults to 0. */
  gap?: number;
  /** Twist around `target.z` in degrees (anticlockwise seen from `+target.z`). Defaults to 0. */
  turn?: number;
  /**
   * When `false` (default), faces oppose (`mine.z -> -target.z`, face-to-face).
   * When `true`, faces align in the same direction (`mine.z -> +target.z`, e.g. button top flush with panel top).
   */
  flush?: boolean;
}

/**
 * Geometric selector for `Shape.piece(query)`: picks ONE solid from a
 * multi-piece shape (such as one side of `splitAt()` or a trimmed solid)
 * without relying on raw index order.
 */
export interface PieceQuery {
  /** Pick the piece furthest along this direction (`"+x"`, `"-z"`, `"top"`, `[x, y, z]`, or `{ frame, axis }`). */
  at?: DirectionRef | { frame: Frame; axis: AxisDirection };
  /** Coordinate frame scoping cardinal `at` directions and `nearest` coordinates. */
  in?: Frame;
  /** Pick the piece with the `"largest"` or `"smallest"` volume. */
  size?: "largest" | "smallest";
  /** Pick the piece whose centroid is nearest to `[x, y, z]` mm (local to `in` when given). */
  nearest?: [number, number, number];
}

/** Options for `Shape.splitAt`: which way the cut goes, and the seam it follows. */
export interface SplitOptions {
  /** The direction `height` is measured along and the cut is square to; the way the shape prints unless given. */
  up?: PrintAxis | [number, number, number];
  /**
   * The curve the cut follows so the halves lock: `"puzzle"`, `"dovetail"`, or
   * an open line of `[out, across]` entries.
   */
  seam?: ReadySeamName | SectionEntry[];
  /** Room left between the halves all along the seam, mm; the brief's `jointGapMm` unless given, else 0.2. */
  gap?: number;
  /** Loose pins across a flat cut, returned after the two sides: how many, or their sizes too. */
  pins?: number | PinOptions;
  /**
   * The same number cut into both sides where it does not show: `true` counts
   * 1, 2, 3 over the part's cuts, or give your own word. On a hidden cut face,
   * or by a seam on the side that lies on the bed.
   */
  mark?: true | string;
}

/** Loose pins that keep the two sides of a flat cut in line. Each prints lying down, so its layers run along it. */
export interface PinOptions {
  count: number;
  /** Width across the flats, mm; what the cut face has room for unless given, at most 12. */
  across?: number;
  /** How far each goes into each side, mm; up to twice `across` unless given. */
  deep?: number;
  /** Your own outline about [0, 0] in place of the ready eight-sided one, its y up as the pin prints. */
  outline?: SectionEntry[];
  /** Room left all round, mm; the brief's `jointGapMm` unless given, else 0.2. */
  gap?: number;
}

/** Options for `Shape.shell`: faces to open and how inside corners meet. */
export interface ShellOptions {
  /**
   * Face(s) to open, removing them to make an open-top enclosure or hollow
   * tube via `BRepOffsetAPI_MakeThickSolid`. Pass a selection from the same
   * shape: `box.faces({ facing: "+z" }).expect({ count: 1 })`.
   */
  open?: FaceSelection | FaceQuery;
  /**
   * How the inner cavity handles inside corners: `"round"` (default, constant
   * wall thickness everywhere) or `"sharp"` (extends inner walls to meet).
   */
  corners?: "round" | "sharp";
}

/**
 * A composable query over B-rep edges.
 *
 * Filters and set algebra (`any`, `not`) run first; reductions (`band`, `at`,
 * `nearest`) always measure over the surviving edges, in `in`'s coordinate
 * frame when given.
 */
export interface EdgeQuery {
  /** Match edges bordering at least one face facing this direction (`"+z"`, `"top"`, `deck.z`). */
  facing?: DirectionRef;
  /** Straight edge parallel to this axis or vector (`"z"`, `deck.x`, `[1, 0, 0]`). */
  parallel?: AxisRef;
  /** `"line"`, `"circle"` (any circular arc), or `"spline"` (any other curve). */
  curve?: "line" | "circle" | "spline";
  /** `"hole"` (circular hole rim) or `"boundary"` (free edge of an open surface). */
  role?: "hole" | "boundary";
  /** `"convex"` (outside corner), `"concave"` (inside), or `"smooth"` (tangent-continuous). */
  dihedral?: "convex" | "concave" | "smooth";
  /** Only edges at least this long, in mm. */
  longerThan?: number;
  /** Only edges of these tagged features. */
  on?: string | string[];
  /** Only edges lying between one face from each of two tagged features (the seam). */
  between?: [string, string];
  /** Match edges created by this named Boolean or treatment operation. */
  generatedBy?: string;
  /** Extrema of the surviving edges' centres (scoped to `in` when given). */
  at?: Partial<Record<"x" | "y" | "z", "min" | "max">>;
  /** Keep edges whose centre lies within `[min, max]` mm along an axis (scoped to `in`). */
  band?: AxisBands;
  /** Keep the surviving edge(s) nearest to `[x, y, z]` mm (local to `in` when given). */
  nearest?: [number, number, number];
  /** Scope `at`, `band`, `nearest`, and cardinal `facing`/`parallel` into this `Frame`. */
  in?: Frame;
  /** Union (OR) of edge sub-queries so multiple edge groups treat in one pass with a shared corner patch. */
  any?: EdgeQuery[];
  /** Subtract edges matching this sub-query before `band`/`at`/`nearest` run. */
  not?: EdgeQuery;
  /**
   * Match an edge touching a face with this outward normal.
   *
   * @remarks
   * Legacy v1 spelling of `facing`; prefer `facing: "+z"` in new scripts.
   */
  adjacentTo?: { faceNormal: AxisDirection };
}

/**
 * An `EdgeQuery` object (recommended) or a compact directional string such as
 * `">Z and |X"`, resolved anew on every build.
 */
export type EdgeSelector = string | EdgeQuery;

/** A positional query over B-rep vertices for a corner treatment. */
export interface VertexQuery {
  /** Match surviving vertices at the requested extrema (scoped to `in` when given). */
  at?: Partial<Record<"x" | "y" | "z", "min" | "max">>;
  /** Keep vertices within `[min, max]` mm along an axis (scoped to `in`). */
  band?: AxisBands;
  /** Keep the surviving vertex/vertices nearest to `[x, y, z]` mm. */
  nearest?: [number, number, number];
  /** Scope `at`, `band`, and `nearest` into this `Frame`. */
  in?: Frame;
  /** Union (OR) of vertex sub-queries. */
  any?: VertexQuery[];
  /** Subtract vertices matching this sub-query before reductions run. */
  not?: VertexQuery;
}

/** A vertex query object or compact directional string such as `">X and >Y and >Z"`. */
export type VertexSelector = string | VertexQuery;

/**
 * What a selector must resolve to, checked on the shape the operation runs
 * against, so a selector that drifts fails aloud instead of changing other
 * geometry. At least one field.
 *
 * - `count` is the exact entity count (`edges` in an `evaluate_part` reply for
 *   treatments, or the face count on `.faces(...)`).
 * - `atLeast` and `atMost` bound a count written before it is known.
 *
 * @example box(40, 20, 10).edges({ parallel: "z" }).expect({ count: 4 }).fillet(2)
 */
export interface EdgeExpectation {
  /** The exact number of selected faces, edges, or vertices the selector must match. */
  count?: number;
  /** The fewest the selector may match. */
  atLeast?: number;
  /** The most the selector may match. */
  atMost?: number;
}

/**
 * A surface appearance for `Shape.material`, in glTF's terms. Glossy is low
 * `roughness`.
 *
 * @example box(20, 10, 2).material({ color: "#c9ccd1", metalness: 1, roughness: 0.35 })  // aluminium
 *
 * @remarks
 * More looks: `{ color: "#e8702a", roughness: 0.3, clearcoat: 1 }` lacquered
 * paint, `{ color: "#9fd4ff", opacity: 0.35, roughness: 0.1 }` a clear cover,
 * `{ color: "#202020", emissive: "#30ff60" }` a lit LED.
 */
export interface Material {
  /** `#rrggbb` or `#rgb`. */
  color: string;
  /** 0 mirror-smooth to 1 fully diffuse. Defaults to 0.5. */
  roughness?: number;
  /** 0 plastic or paint to 1 bare metal. Defaults to 0. */
  metalness?: number;
  /** 1 solid, towards 0 see-through; above 0. Defaults to 1. Window only. */
  opacity?: number;
  /** A colour the surface glows with, `#rrggbb` or `#rgb`. Defaults to none. Window only. */
  emissive?: string;
  /** A clear glossy layer over the surface, 0 to 1. Defaults to 0. Window only. */
  clearcoat?: number;
}

/** How a fillet closes the corner where several of its edges meet. */
export interface FilletOptions {
  /** Rolling-ball is available now; setback is reserved for the exact backend. */
  corner?: "rollingBall" | "setback";
}

/** How a `smooth()` eases in. */
export interface SmoothOptions {
  /** Where the curve starts: `reach` × radius from a square edge. 1.25 (less wall, a tighter start) to 2 (a longer ease, a tighter middle); 1.53, an iPhone corner's, when left out. */
  reach?: number;
}

/** @internal A fillet's recipe as the graph holds it: `smooth()` writes the last two. */
export interface FilletRecipe extends FilletOptions, SmoothOptions {
  continuity?: "tangent" | "curvature";
}

/**
 * A chamfer's unequal legs, and how chamfers meet where selected edges share
 * a corner.
 *
 * - `face` with `other` or `angle` makes the two legs differ; without them
 *   both are `distance`.
 * - `face` is required with either, and names one face of every selected
 *   edge.
 */
export interface ChamferOptions {
  /** Planar chamfer is available now; miter and blend are reserved for the exact backend. */
  corner?: "chamfer" | "miter" | "blend";
  /**
   * The face `distance` lies on: its outward normal (`"-z"` is the
   * underside), or `{ on: tag }` for a face carrying that tag.
   */
  face?: AxisDirection | { on: string };
  /** The distance on each edge's other face, mm. */
  other?: number;
  /** In place of `other`: the angle between the bevel and `face`, degrees. */
  angle?: number;
}

/** @internal The position of a treatment call in the editor source. */
export interface SourceLocation {
  /** One-based line in the script, not in the generated Function wrapper. */
  line: number;
  /** One-based column of the treatment method name. */
  column: number;
  method: "fillet" | "chamfer" | "smooth" | "squircle";
}

/** @internal A selected-edge treatment node and the source call that authored it. */
export interface TreatmentSource {
  node: number;
  kind: "fillet" | "chamfer";
  source?: SourceLocation;
}

type TreatmentCall = Omit<TreatmentSource, "node">;

/** A treatment's own expectation and how to make it again with one, for `.expect` written after it. */
interface Expectable {
  expectation?: EdgeExpectation;
  rebuild: (expectation: EdgeExpectation) => Shape;
}

/** @internal Wraps an editor treatment call with its syntax-derived location. */
export function __parcadTreatmentSource<T>(source: SourceLocation, run: () => T): T {
  const previous = runState.activeTreatmentSource;
  runState.activeTreatmentSource = source;
  try {
    return run();
  } finally {
    runState.activeTreatmentSource = previous;
  }
}

export { type Emit, type Expectable, type TreatmentCall };
