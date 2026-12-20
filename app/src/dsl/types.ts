import { runState } from "./state";
import { Shape } from "./shape";

export type Vec3 = { x: number; y: number; z: number };

type Emit = (childIds: number[]) => Record<string, unknown>;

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

/** The outward normal of a face, as `adjacentTo` spells it. */
export type AxisDirection = "+x" | "-x" | "+y" | "-y" | "+z" | "-z";

/**
 * A topology-aware alternative to the compact directional selector string.
 * Any other key is refused, naming the one it most likely meant.
 */
export interface EdgeQuery {
  /** Match edges created by this named Boolean operation. */
  generatedBy?: string;
  /**
   * `"line"`, `"circle"` (any circular arc) or `"spline"` (anything else:
   * section curves, and the ellipses and intersection curves booleans leave).
   */
  curve?: "line" | "circle" | "spline";
  /**
   * `"hole"`: a circular hole rim, not the rim of an outside boss.
   * `"boundary"`: a free edge, where a surface ends (one face on it); what
   * `.patch()` fills and what a surface report measures as open. A closed
   * solid has none.
   */
  role?: "hole" | "boundary";
  /** Match an edge touching a face with this outward normal. */
  adjacentTo?: { faceNormal: AxisDirection };
  /** Match edge centres at the requested document extrema. */
  at?: Partial<Record<"x" | "y" | "z", "min" | "max">>;
  /**
   * `convex` (an outside corner), `concave` (inside) or `smooth` (no corner:
   * a fillet's boundary). Fillets and chamfers skip smooth edges unless asked
   * for them.
   */
  dihedral?: "convex" | "concave" | "smooth";
  /** A straight edge parallel to this axis: the object form of `|Z`. */
  parallel?: "x" | "y" | "z";
  /** Only edges at least this long, in mm: what keeps a sliver out of a cosmetic pass. */
  longerThan?: number;
  /**
   * Only edges of these tagged features. `{ on: "lip", at: { z: "max" } }` is
   * the lip's own top rim: `at` is then measured among the lip's edges. Tags
   * survive booleans, fillets, chamfers and moves, not offset, shell or
   * intersect.
   */
  on?: string | string[];
  /** Only edges with one face from each of two features: the seam where one meets the other. */
  between?: [string, string];
  /**
   * Every edge the rest of this query matches, except those this sub-query
   * matches. `{ dihedral: "convex", not: { parallel: "z" } }` is every
   * outside edge but the upright ones.
   *
   * - Taken away before `at` picks extrema, so an extremum is the highest of
   *   what is left rather than the highest edge if it survives.
   * - One level: a `not` inside a `not` is refused, and so is an empty one.
   * - Prefer a positive term where there is one — `{ dihedral: "convex" }`
   *   says more than `{ not: { dihedral: "concave" } }`.
   */
  not?: EdgeQuery;
}

/**
 * A string query or an `EdgeQuery`, resolved anew on every build. `>Z` is
 * furthest in +Z, `<Y` furthest in -Y, `|X` parallel to X, joined by `and`:
 * `>Z and >Y and |X` is the top edge at +Y running along X.
 */
export type EdgeSelector = string | EdgeQuery;

/** A positional query over B-rep vertices for a corner treatment. */
export interface VertexQuery {
  /** Match vertices at the requested document extrema. */
  at?: Partial<Record<"x" | "y" | "z", "min" | "max">>;
}

/** A compact vertex selector such as `>X and >Y and >Z`, or a vertex query. */
export type VertexSelector = string | VertexQuery;

/**
 * What a selector must resolve to, checked on the shape the treatment runs
 * against, so a selector that drifts fails aloud instead of treating other
 * edges. At least one field.
 *
 * - `count` is the number `edges` in an evaluate_part reply's `treatments`
 *   reports for that treatment: paste it from a reply, never count by hand.
 * - `atLeast` and `atMost` are for an expectation written before the count is
 *   known: `{ atLeast: 1 }` says the selector must find something.
 *
 * @example box(40, 20, 10).edges("|Z").expect({ count: 4 }).fillet(2)
 */
export interface EdgeExpectation {
  /** The exact number of selected edges or vertices the selector must match. */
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

/** How a constant-radius edge fillet meets its neighbouring faces. */
export interface FilletOptions {
  /** Tangent (G1) is `fillet()`; curvature (G2) is `smooth()`, which sets it. */
  continuity?: "tangent" | "curvature";
  /** Rolling-ball is available now; setback is reserved for the exact backend. */
  corner?: "rollingBall" | "setback";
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
