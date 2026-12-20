import { parseEdgeSelector, parseVertexSelector, queryShapeError } from "../selectors";
import { runState } from "./state";
import { Shape } from "./shape";
import { type ChamferOptions, type EdgeExpectation, type EdgeSelector, type FilletOptions, type SourceLocation, type Vec3, type VertexSelector } from "./types";

function treatmentSource(method: SourceLocation["method"]): SourceLocation | undefined {
  if (runState.importing.length) return undefined;
  if (runState.activeTreatmentSource?.method === method) return runState.activeTreatmentSource;
  const line = new Error().stack
    ?.split("\n")
    .map((frame) => frame.match(/parcad-editor\.js:(\d+):(\d+)/))
    .find((match): match is RegExpMatchArray => match !== null);
  if (!line) return undefined;
  // Two lines `new Function` puts above the body, and the one the part's block opens.
  return { line: Number(line[1]) - 3, column: Number(line[2]), method };
}

function isQuery(value: unknown): value is object {
  return typeof value === "object" && value !== null && !Array.isArray(value) && !(value instanceof Shape);
}

function describeValue(value: unknown): string {
  if (value instanceof Shape) return "a shape";
  if (Array.isArray(value)) return "an array";
  return typeof value === "function" ? "a function" : String(value);
}

/** An argument as the caller wrote it, for a refusal that quotes the call back. */
function describeArgument(value: unknown): string {
  if (value instanceof Shape) return "a shape";
  if (typeof value === "string") return JSON.stringify(value);
  if (typeof value === "function") return "a function";
  if (Array.isArray(value) || (typeof value === "object" && value !== null)) {
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

/** An axis name or a vector as the vector, or undefined for anything else. */
function axisVector(axis: unknown): Vec3 | undefined {
  if (axis === "x") return { x: 1, y: 0, z: 0 };
  if (axis === "y") return { x: 0, y: 1, z: 0 };
  if (axis === "z") return { x: 0, y: 0, z: 1 };
  if (Array.isArray(axis) && axis.length === 3) return axisVector({ x: axis[0], y: axis[1], z: axis[2] });
  if (typeof axis !== "object" || axis === null || Array.isArray(axis)) return undefined;
  const { x, y, z } = axis as Record<string, unknown>;
  if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) return undefined;
  if (x === 0 && y === 0 && z === 0) return undefined;
  return { x: x as number, y: y as number, z: z as number };
}

function refuseSelector(value: unknown, call: string, entity: "edge" | "corner", examples: string): never {
  const why =
    value === undefined
      ? `needs a selector; leaving it out does not select every ${entity}`
      : `takes a selector, not ${describeValue(value)}`;
  throw new Error(`${call} ${why}. Write ${examples}.`);
}

function assertEdgeSelector(selector: EdgeSelector, call: string, write: (selector: string) => string) {
  if (typeof selector === "string") {
    // The full grammar, not just a non-empty check: this used to accept any
    // non-blank string and let `>Q` survive until the kernel parsed it.
    try {
      parseEdgeSelector(selector);
    } catch (e) {
      // An error is read at the moment of need, where a tool description
      // was read once at the start: the refusal names the tool that parses
      // a selector without building anything. Only where that tool exists —
      // the sandbox agents' scripts run in — and not in the editor.
      if (e instanceof Error && "__parcadNative" in globalThis) {
        e.message += `. check_selector with selector: ${JSON.stringify(selector)} parses one without building anything.`;
      }
      throw e;
    }
    return;
  }
  if (!isQuery(selector)) {
    refuseSelector(
      selector,
      call,
      "edge",
      `${write('">Z"')} for the edges furthest in +Z, or ${write('{ dihedral: "convex" }')} for every outside edge`,
    );
  }
  const shape = queryShapeError(selector as Record<string, unknown>, "edge");
  if (shape) throw new Error(shape);
  if (
    !selector.generatedBy &&
    !selector.curve &&
    !selector.role &&
    !selector.adjacentTo &&
    !selector.dihedral &&
    !selector.parallel &&
    selector.longerThan === undefined &&
    !selector.on &&
    !selector.between &&
    (!selector.at || !Object.values(selector.at).some(Boolean))
  ) {
    throw new Error(
      "edge query is empty; specify generatedBy, curve, role, adjacentTo, at, dihedral, parallel, longerThan, on, or between",
    );
  }
  const names = [
    ...(selector.on === undefined ? [] : Array.isArray(selector.on) ? selector.on : [selector.on]),
    ...(selector.between ?? []),
  ];
  if (names.some((name) => typeof name !== "string" || !name.trim())) {
    throw new Error("on and between must name tagged features");
  }
  if (selector.between !== undefined && selector.between.length !== 2) {
    throw new Error("between takes exactly two feature names, e.g. between: [\"arm\", \"hub\"]");
  }
  if (selector.generatedBy !== undefined && !selector.generatedBy.trim()) {
    throw new Error("generatedBy must name a tagged operation");
  }
  if (selector.curve !== undefined && !["line", "circle", "spline"].includes(selector.curve)) {
    throw new Error(`curve must be "line", "circle" or "spline", not ${JSON.stringify(selector.curve)}`);
  }
  if (selector.role !== undefined && !["hole", "boundary"].includes(selector.role)) {
    throw new Error(`role must be "hole" or "boundary", not ${JSON.stringify(selector.role)}`);
  }
  if (selector.dihedral !== undefined && !["convex", "concave", "smooth"].includes(selector.dihedral)) {
    throw new Error(`dihedral must be "convex", "concave" or "smooth", not ${JSON.stringify(selector.dihedral)}`);
  }
  if (selector.parallel !== undefined && !["x", "y", "z"].includes(selector.parallel)) {
    throw new Error(`parallel must be "x", "y" or "z", not ${JSON.stringify(selector.parallel)}`);
  }
  if (selector.longerThan !== undefined && !(selector.longerThan > 0)) {
    throw new Error("longerThan must be a length in mm greater than zero");
  }
}

/** `shape.fillet(2)` with no selector: the fix is a second argument, in the call as written. */
/** A treatment's size and selector in either order: a number and a selector say which is which. */
function sizeFirst(first: number | EdgeSelector, second: EdgeSelector | number): [number, EdgeSelector] {
  return typeof first !== "number" && typeof second === "number" ? [second, first] : [first as number, second as EdgeSelector];
}

function assertTreatmentSelector(selector: EdgeSelector, method: "fillet" | "chamfer", size: unknown) {
  const args = typeof size === "number" ? String(size) : method === "fillet" ? "radius" : "distance";
  assertEdgeSelector(selector, `${method}(${args})`, (s) => `.${method}(${args}, ${s})`);
}

function assertVertexSelector(selector: VertexSelector) {
  if (typeof selector === "string") {
    // Previously a regex that collapsed every syntax mistake into the one
    // message about `|X`. The shared parser names the actual fault instead.
    parseVertexSelector(selector);
    return;
  }
  if (!isQuery(selector)) {
    refuseSelector(
      selector,
      "vertices()",
      "corner",
      '.vertices(">X and >Y and >Z") for the corner furthest in +X, +Y and +Z, or .edges({ dihedral: "convex" }) for every outside edge',
    );
  }
  const shape = queryShapeError(selector as Record<string, unknown>, "vertex");
  if (shape) throw new Error(shape);
  if (!selector.at || !Object.values(selector.at).some(Boolean)) {
    throw new Error("vertex query is empty; specify at");
  }
}

function assertEdgeExpectation(expectation: EdgeExpectation) {
  const { count, atLeast, atMost } = expectation ?? {};
  const given = [count, atLeast, atMost].filter((n) => n !== undefined);
  if (!isQuery(expectation) || given.length === 0) {
    throw new Error(
      "expect takes { count: n } — n from `edges` on the treatment in an evaluate_part reply — or " +
        "{ atLeast: n }, { atMost: n } for an expectation written before the count is known. Got " +
        `${describeArgument(expectation)}.`,
    );
  }
  for (const [name, value] of [["count", count], ["atLeast", atLeast], ["atMost", atMost]] as const) {
    if (value !== undefined && !(Number.isInteger(value) && value >= 0)) {
      throw new Error(`expect ${name} must be a whole number, not ${describeArgument(value)}`);
    }
  }
  if (count === 0 || atMost === 0) {
    throw new Error("expect of zero can never hold: an edge treatment must select at least one edge");
  }
  if (atLeast !== undefined && atMost !== undefined && atLeast > atMost) {
    throw new Error(`expect atLeast ${atLeast} is above atMost ${atMost}, which nothing can satisfy`);
  }
  if (count !== undefined && ((atLeast !== undefined && count < atLeast) || (atMost !== undefined && count > atMost))) {
    throw new Error(`expect count ${count} is outside atLeast ${atLeast ?? 0} to atMost ${atMost ?? "any"}`);
  }
}

function assertFilletOptions(options?: FilletOptions) {
  if (!options) return;
  if (options.continuity && options.continuity !== "tangent" && options.continuity !== "curvature") {
    throw new Error('fillet continuity must be "tangent" or "curvature"');
  }
  if (options.corner && options.corner !== "rollingBall" && options.corner !== "setback") {
    throw new Error('fillet corner must be "rollingBall" or "setback"');
  }
}

const CHAMFER_FACES = ["+x", "-x", "+y", "-y", "+z", "-z"];

const UNEQUAL_CHAMFER = 'chamfer(1.2, { face: "-z", other: 0.4 })';

function assertChamferOptions(options?: ChamferOptions) {
  if (options === undefined) return;
  if (!isQuery(options)) {
    throw new Error(
      `chamfer options are an object, as in ${UNEQUAL_CHAMFER} for unequal legs, not ${describeArgument(options)}.`,
    );
  }
  const unknown = Object.keys(options).filter((key) => !["corner", "face", "other", "angle"].includes(key));
  if (unknown.length > 0) {
    throw new Error(
      `chamfer options have no key ${unknown.map((key) => JSON.stringify(key)).join(", ")}. ` +
        `They are face, other and angle, as in ${UNEQUAL_CHAMFER}: 1.2 mm on the face facing -z, 0.4 mm on each edge's other face.`,
    );
  }
  if (
    options.corner &&
    options.corner !== "chamfer" &&
    options.corner !== "miter" &&
    options.corner !== "blend"
  ) {
    throw new Error('chamfer corner must be "chamfer", "miter", or "blend"');
  }
  const { face, other, angle } = options;
  if (face === undefined && other === undefined && angle === undefined) return;
  if (face === undefined) {
    throw new Error(
      `a chamfer with ${other !== undefined ? "other" : "angle"} needs face: which of each edge's two faces the distance lies on, ` +
        `as its outward normal or { on: tag }. Write ${UNEQUAL_CHAMFER}.`,
    );
  }
  const tagged = isQuery(face) && typeof (face as { on?: unknown }).on === "string" && Object.keys(face).length === 1;
  if (!tagged && !(typeof face === "string" && CHAMFER_FACES.includes(face))) {
    const meant = typeof face === "string" ? CHAMFER_FACES.find((known) => known === (face.length === 1 ? `+${face}` : face).toLowerCase()) : undefined;
    throw new Error(
      `chamfer face must be "+x", "-x", "+y", "-y", "+z" or "-z", the outward normal of the face the distance lies on, ` +
        `or { on: tag } for a tagged face, not ${describeArgument(face)}${meant ? ` (write "${meant}" instead)` : ""}.`,
    );
  }
  if (other !== undefined && angle !== undefined) {
    throw new Error("a chamfer takes other or angle, not both: each fixes the bevel on its own. Keep one.");
  }
  if (other === undefined && angle === undefined) {
    throw new Error(
      `a chamfer with face needs the leg on each edge's other face: other in mm, or angle in degrees. Write ${UNEQUAL_CHAMFER}.`,
    );
  }
  if (other !== undefined && !(typeof other === "number" && Number.isFinite(other) && other > 0)) {
    throw new Error(`chamfer other must be a distance in mm above zero, not ${describeArgument(other)}.`);
  }
  if (angle !== undefined && !(typeof angle === "number" && angle > 0 && angle < 180)) {
    throw new Error(
      `chamfer angle must be in degrees, above 0 and below the turn between the edge's two faces (90 on a square edge), not ${describeArgument(angle)}.`,
    );
  }
}

/** A chamfer's options as the node carries them: the corner in `recipe`, the legs in `unequal`. */
function chamferFields(options?: ChamferOptions): { recipe?: { corner: string }; unequal?: Omit<ChamferOptions, "corner"> } {
  if (!options) return {};
  const { corner, ...legs } = options;
  return {
    recipe: corner ? { corner } : undefined,
    unequal: legs.face !== undefined ? legs : undefined,
  };
}

/** Whether `value` is chamfer options written where the expectation goes: `.chamfer(1.2, "<Z", { face: "-z", other: 0.4 })`. */
function isChamferOptions(value: unknown): value is ChamferOptions {
  return isQuery(value) && ["corner", "face", "other", "angle"].some((key) => key in (value as object));
}

/** A selected edge set, ready for an edge-specific operation. */
export class EdgeSelection {
  /** @internal */
  constructor(
    private readonly owner: Shape,
    private readonly selector: EdgeSelector,
    private readonly expectation?: EdgeExpectation,
  ) {}

  /**
   * Require this selector to resolve to exactly `count` edges.
   *
   * This turns a topology edit that changes the target set into a clear build
   * error instead of silently filleting a different number of edges.
   */
  expect(expectation: EdgeExpectation): EdgeSelection {
    assertEdgeExpectation(expectation);
    return new EdgeSelection(this.owner, this.selector, expectation);
  }

  /**
   * Round the selected logical edges by `radius` millimetres.
   *
   * - A fillet whose stripe runs over a hole cut before it is built before
   *   that cut, and the cut made again through it: the hole stays through.
   *   The reply's treatment lists the cuts as `before_cuts`.
   * - The default recipe is tangent, rolling-ball. Other valid recipes are
   *   kept in the intent graph but the exact backend refuses them until it
   *   can produce that geometry exactly.
   */
  fillet(radius: number, options?: FilletOptions): Shape {
    return this.owner.fillet(
      radius,
      this.selector,
      this.expectation,
      options,
      treatmentSource("fillet"),
    );
  }

  /**
   * Bevel the selected edges: `distance` mm back along both faces of each,
   * or with `{ face, other }` by two different distances.
   *
   * - `{ face: "-z", other: 0.4 }`: `distance` lies on the face whose outward
   *   normal is -z, 0.4 mm on each edge's other face. `{ face, angle: 30 }`
   *   gives the bevel's angle to `face` in degrees instead of `other`.
   * - `face` may be `{ on: tag }`, a face carrying that tag.
   * - Every selected edge must have exactly one such face, or the build is
   *   refused: an upright edge has no `"-z"` face.
   * - A chamfer that runs over a hole cut before it is built before that cut,
   *   and the cut made again through it, as a fillet is.
   *
   * @example
   *     // a 40 × 30 × 10 block with its four bed edges relieved 1.2 mm across the bed and 0.4 mm up the walls:
   *     // 12000 − 0.24·(2·40 + 2·30) + (4/3)·1.2²·0.4 = 11,967.168 mm³, standing on 37.6 × 27.6 mm
   *     return box(40, 30, 10).edges("<Z").chamfer(1.2, { face: "-z", other: 0.4 });
   *
   * @remarks
   * Both legs are measured on the built solid and a bevel that is not the
   * one asked for is refused. OpenCASCADE gives a chain of edges that meet
   * without a corner one bevel, so `face` must name the same side of the
   * whole chain.
   */
  chamfer(distance: number, options?: ChamferOptions): Shape {
    return this.owner.chamfer(
      distance,
      this.selector,
      this.expectation,
      options,
      treatmentSource("chamfer"),
    );
  }

  /**
   * Round the selected edges with a blend that is curvature-continuous (G2)
   * to the faces it joins: no crease and no change in curvature where it
   * meets them, where a `fillet()` leaves a kink in the reflection.
   *
   * - It meets the faces along the same lines as `fillet(radius)`, at the
   *   same depth, so the two are interchangeable.
   * - Every edge must run face to face: three or more selected edges meeting
   *   at a corner are refused, naming the corner. `fillet()` those.
   * - The reply's `curvature_jump_per_mm` is the step in curvature measured
   *   where the blend meets the part: 0 here, 1/radius for a fillet.
   *
   * @example return box(40, 30, 10).edges("|Z").expect({ count: 4 }).smooth(4);
   *
   * @remarks
   * The section is a quintic through the rolling ball's contact points,
   * leaving each face along the circle's tangent with the face's own normal
   * curvature in that direction (zero on a plane, 1/r across a cylinder),
   * and passing through the circle's midpoint. Two surfaces tangent along a
   * curve are G2 when their normal curvatures agree in one transverse
   * direction (Pegna and Wolter), which is what the kernel measures at 33
   * points of every rail after building. The blend is a vendored kernel
   * patch, vendor/occt-sys/patches/0006, inside OpenCASCADE's own fillet
   * machinery; a three-edge corner has no G2 patch there yet, which is why
   * it is refused rather than built G1. `.vertices()` has no `smooth()` for
   * the same reason: every corner vertex of a solid is such a corner.
   */
  smooth(radius: number, options?: Omit<FilletOptions, "continuity">): Shape {
    return this.owner.fillet(
      radius,
      this.selector,
      this.expectation,
      { ...options, continuity: "curvature" },
      treatmentSource("smooth"),
    );
  }

  /**
   * The same blend as {@link smooth}, under the name a "squircle" corner is
   * asked for; a true squircle is a 2D superellipse, this is a 3D blend.
   *
   * @example return box(40, 30, 10).edges("|Z").squircle(4);
   */
  squircle(radius: number, options?: Omit<FilletOptions, "continuity">): Shape {
    return this.owner.fillet(
      radius,
      this.selector,
      this.expectation,
      { ...options, continuity: "curvature" },
      treatmentSource("squircle"),
    );
  }

  /**
   * A new surface filling the closed loop of free edges selected: Fusion's
   * Patch.
   *
   * - Select with `{ role: "boundary" }`, narrowed by `at` or `on`. Every
   *   selected edge must be a free edge, and together they must close.
   * - Returns the patch alone. `stitchSurfaces(surface, patch)` joins it.
   * - `tangent: true` makes the fill meet its neighbours smoothly.
   * - A fill more than 0.01 mm off its edges, or 1° off tangent, is refused.
   *
   * @example
   *     // a radius-20 tube 30 tall, patched at both ends: a 37,699 mm³ cylinder
   *     const tube = surfaceExtrude([[20, 0], { through: [0, 20] }, [-20, 0], { through: [0, -20] }], 30, { closed: true });
   *     const lid = tube.edges({ role: "boundary", at: { z: "max" } }).patch();
   *     const floor = tube.edges({ role: "boundary", at: { z: "min" } }).patch();
   *     return stitchSurfaces(tube, lid, floor);
   *
   * @remarks
   * A flat loop is filled with the exact plane, any other with a filling
   * surface through its edges whose distance from them is measured.
   */
  patch(options: { tangent?: boolean } = {}): Shape {
    const extra = Object.keys(options ?? {}).filter((k) => k !== "tangent");
    if (extra.length) throw new Error(`patch takes { tangent }; ${extra.join(", ")} is not an option`);
    const tangent = options.tangent ?? false;
    const selector = this.selector;
    const expect = this.expectation;
    return new Shape(
      ([child]) => ({ op: "patch", child, selector, ...(expect ? { expect } : {}), ...(tangent ? { tangent } : {}) }),
      [this.owner],
    );
  }
}

/** A selected corner-vertex set, expanded to incident edges by the exact backend. */
export class VertexSelection {
  /** @internal */
  constructor(
    private readonly owner: Shape,
    private readonly selector: VertexSelector,
    private readonly expectation?: EdgeExpectation,
  ) {}

  /** Require this selector to resolve to exactly `count` corner vertices. */
  expect(expectation: EdgeExpectation): VertexSelection {
    assertEdgeExpectation(expectation);
    return new VertexSelection(this.owner, this.selector, expectation);
  }

  /** Round every incident edge at the selected corner vertices. */
  fillet(radius: number, options?: FilletOptions): Shape {
    return this.owner.filletVertices(
      radius,
      this.selector,
      this.expectation,
      options,
      treatmentSource("fillet"),
    );
  }

  /** Bevel every incident edge at the selected corner vertices. */
  chamfer(distance: number, options?: ChamferOptions): Shape {
    return this.owner.chamferVertices(
      distance,
      this.selector,
      this.expectation,
      options,
      treatmentSource("chamfer"),
    );
  }

}

function fullHex(name: string, color: string | undefined): string {
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color ?? "")?.[1];
  if (!hex) {
    throw new Error(`material ${name} ${JSON.stringify(color)} is not a hex colour; write it as "#c83c32" or "#c33"`);
  }
  return `#${(hex.length === 3 ? [...hex].map((c) => c + c).join("") : hex).toLowerCase()}`;
}

export { assertChamferOptions, assertEdgeExpectation, assertEdgeSelector, assertFilletOptions, assertTreatmentSelector, assertVertexSelector, axisVector, chamferFields, describeArgument, fullHex, isChamferOptions, sizeFirst, treatmentSource };
