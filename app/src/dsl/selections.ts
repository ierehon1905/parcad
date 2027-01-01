import { parseEdgeSelector, parseVertexSelector, queryShapeError } from "../selectors";
import { serializeSelectorValue } from "./frame-ref";
import { Frame, isLocalFrame, makeSymbolicFrame, symbolicRefOf } from "./frames";
import { Shape } from "./shape";
import { runState } from "./state";
import {
  type ChamferOptions,
  type EdgeExpectation,
  type EdgeQuery,
  type EdgeSelector,
  type FaceQuery,
  type FaceSelector,
  type FilletOptions,
  type FilletRecipe,
  type SmoothOptions,
  type SourceLocation,
  type Vec3,
  type VertexQuery,
  type VertexSelector,
} from "./types";

function treatmentSource(method: SourceLocation["method"]): SourceLocation | undefined {
  if (runState.importing.length) return undefined;
  if (runState.activeTreatmentSource?.method === method) return runState.activeTreatmentSource;
  const line = new Error().stack
    ?.split("\n")
    .map((frame) => frame.match(/parcad-editor\.js:(\d+):(\d+)/))
    .find((match): match is RegExpMatchArray => match !== null);
  if (!line) return undefined;
  return { line: Number(line[1]) - 3, column: Number(line[2]), method };
}

function isQuery(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value) && !(value instanceof Shape) && !(value instanceof Frame);
}

function describeValue(value: unknown): string {
  if (value instanceof Shape) return "a shape";
  if (value instanceof Frame) return "a frame";
  if (Array.isArray(value)) return "an array";
  return typeof value === "function" ? "a function" : String(value);
}

/** An argument as the caller wrote it, for a refusal that quotes the call back. */
function describeArgument(value: unknown): string {
  if (value instanceof Shape) return "a shape";
  if (value instanceof Frame) return "a frame";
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

function refuseSelector(value: unknown, call: string, entity: "edge" | "corner" | "face", examples: string): never {
  const why =
    value === undefined
      ? `needs a selector; leaving it out does not select every ${entity}`
      : `takes a selector, not ${describeValue(value)}`;
  throw new Error(`${call} ${why}. Write ${examples}.`);
}

/** Strip Frame's private `outline` field, preserve symbolic FrameRef AST, and leave LocalFrame for queryShapeError. */
function normalizeFrameValue(value: unknown): unknown {
  if (value instanceof Frame) {
    const sym = symbolicRefOf(value);
    if (sym) return sym;
    return { origin: [...value.origin], x: [...value.x], y: [...value.y], z: [...value.z] };
  }
  if (isLocalFrame(value)) return value;
  return value;
}

/** Shallow-copy a query object with any `Frame` in `in` (and recursively in `any`/`not`) normalized for JSON. */
function normalizeQueryObject(query: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, val] of Object.entries(query)) {
    if (val === undefined) continue;
    if (key === "in") {
      out[key] = normalizeFrameValue(val);
    } else if (key === "not" && isQuery(val)) {
      out[key] = normalizeQueryObject(val);
    } else if (key === "any" && Array.isArray(val)) {
      out[key] = val.map((item) => (isQuery(item) ? normalizeQueryObject(item) : item));
    } else {
      out[key] = val;
    }
  }
  return out;
}

function hasAnyValue(obj: unknown): boolean {
  return isQuery(obj) && Object.values(obj).some((v) => v !== undefined && v !== null);
}

function validateEdgeQueryFields(q: EdgeQuery) {
  const names = [
    ...(q.on === undefined ? [] : Array.isArray(q.on) ? q.on : [q.on]),
    ...(q.between ?? []),
  ];
  if (names.some((name) => typeof name !== "string" || !name.trim())) {
    throw new Error("on and between must name tagged features");
  }
  if (q.between !== undefined && q.between.length !== 2) {
    throw new Error('between takes exactly two feature names, e.g. between: ["arm", "hub"]');
  }
  if (q.generatedBy !== undefined && (typeof q.generatedBy !== "string" || !q.generatedBy.trim())) {
    throw new Error("generatedBy must name a tagged operation");
  }
  if (q.curve !== undefined && !["line", "circle", "spline"].includes(q.curve)) {
    throw new Error(`curve must be "line", "circle" or "spline", not ${JSON.stringify(q.curve)}`);
  }
  if (q.role !== undefined && !["hole", "boundary"].includes(q.role)) {
    throw new Error(
      `role must be "hole" (the rim of a hole) or "boundary" (the free edge of a surface), not ${JSON.stringify(q.role)}. ` +
        'An outside rim is a circle that is no hole: { curve: "circle", facing: "+z", not: { role: "hole" } }',
    );
  }
  if (q.dihedral !== undefined && !["convex", "concave", "smooth"].includes(q.dihedral)) {
    throw new Error(`dihedral must be "convex", "concave" or "smooth", not ${JSON.stringify(q.dihedral)}`);
  }
  if (q.longerThan !== undefined && !(typeof q.longerThan === "number" && Number.isFinite(q.longerThan) && q.longerThan > 0)) {
    throw new Error("longerThan must be a length in mm greater than zero");
  }
  if (q.any) q.any.forEach(validateEdgeQueryFields);
  if (q.not) validateEdgeQueryFields(q.not);
}

function isEmptyEdgeQuery(q: EdgeQuery): boolean {
  return (
    !q.generatedBy &&
    !q.curve &&
    !q.role &&
    !q.facing &&
    !q.adjacentTo &&
    !q.dihedral &&
    !q.parallel &&
    q.longerThan === undefined &&
    !q.on &&
    !q.between &&
    !q.nearest &&
    !q.any?.length &&
    !q.not &&
    !hasAnyValue(q.at) &&
    !hasAnyValue(q.band)
  );
}

function normalizeEdgeSelector(selector: EdgeSelector, call: string, write: (selector: string) => string): EdgeSelector {
  if (typeof selector === "string") {
    try {
      parseEdgeSelector(selector);
    } catch (e) {
      if (e instanceof Error && "__parcadNative" in globalThis) {
        e.message += `. check_selector with selector: ${JSON.stringify(selector)} parses one without building anything.`;
      }
      throw e;
    }
    return selector;
  }
  if (!isQuery(selector)) {
    refuseSelector(
      selector,
      call,
      "edge",
      `${write('">Z"')} for the edges furthest in +Z, or ${write('{ dihedral: "convex" }')} for every outside edge`,
    );
  }
  // Pass through already-constructed face-traversal edge selectors cleanly.
  if ("faces" in selector) return selector as unknown as EdgeSelector;
  const normalized = normalizeQueryObject(selector);
  const shape = queryShapeError(normalized, "edge");
  if (shape) throw new Error(shape);
  const typed = normalized as unknown as EdgeQuery;
  if (isEmptyEdgeQuery(typed)) {
    throw new Error(
      "edge query is empty; specify facing, parallel, curve, role, dihedral, longerThan, on, between, generatedBy, at, band, nearest, any, or not",
    );
  }
  validateEdgeQueryFields(typed);
  return typed;
}

function assertEdgeSelector(selector: EdgeSelector, call: string, write: (selector: string) => string): EdgeSelector {
  return normalizeEdgeSelector(selector, call, write);
}

function validateFaceQueryFields(q: FaceQuery) {
  const names = q.on === undefined ? [] : Array.isArray(q.on) ? q.on : [q.on];
  if (names.some((name) => typeof name !== "string" || !name.trim())) {
    throw new Error("on must name tagged features");
  }
  if (q.any) q.any.forEach(validateFaceQueryFields);
  if (q.not) validateFaceQueryFields(q.not);
}

function isEmptyFaceQuery(q: FaceQuery): boolean {
  return (
    !q.surface &&
    !q.facing &&
    !q.parallel &&
    !q.on &&
    !q.nearest &&
    !q.any?.length &&
    !q.not &&
    !hasAnyValue(q.at) &&
    !hasAnyValue(q.band)
  );
}

function normalizeFaceSelector(selector: FaceSelector, call = "faces()"): FaceSelector {
  if (!isQuery(selector)) {
    refuseSelector(
      selector,
      call,
      "face",
      '.faces({ facing: "+z" }) for upward faces, or .faces({ surface: "cylinder" }) for cylindrical walls',
    );
  }
  const normalized = normalizeQueryObject(selector);
  const shape = queryShapeError(normalized, "face");
  if (shape) throw new Error(shape);
  const typed = normalized as unknown as FaceQuery;
  if (isEmptyFaceQuery(typed)) {
    throw new Error(
      "face query is empty; specify surface, facing, parallel, on, at, band, nearest, any, or not",
    );
  }
  validateFaceQueryFields(typed);
  return typed;
}

function sizeFirst(first: number | EdgeSelector, second: EdgeSelector | number): [number, EdgeSelector] {
  return typeof first !== "number" && typeof second === "number" ? [second, first] : [first as number, second as EdgeSelector];
}

function assertTreatmentSelector(selector: EdgeSelector, method: "fillet" | "chamfer", size: unknown): EdgeSelector {
  const args = typeof size === "number" ? String(size) : method === "fillet" ? "radius" : "distance";
  return normalizeEdgeSelector(selector, `${method}(${args})`, (s) => `.${method}(${args}, ${s})`);
}

function normalizeVertexSelector(selector: VertexSelector): VertexSelector {
  if (typeof selector === "string") {
    parseVertexSelector(selector);
    return selector;
  }
  if (!isQuery(selector)) {
    refuseSelector(
      selector,
      "vertices()",
      "corner",
      '.vertices(">X and >Y and >Z") for the corner furthest in +X, +Y and +Z, or .edges({ dihedral: "convex" }) for every outside edge',
    );
  }
  const normalized = normalizeQueryObject(selector);
  const shape = queryShapeError(normalized, "vertex");
  if (shape) throw new Error(shape);
  const typed = normalized as unknown as VertexQuery;
  if (!hasAnyValue(typed.at) && !hasAnyValue(typed.band) && !typed.nearest && !typed.any?.length && !typed.not) {
    throw new Error("vertex query is empty; specify at, band, nearest, any, or not");
  }
  return typed;
}

function assertVertexSelector(selector: VertexSelector): VertexSelector {
  return normalizeVertexSelector(selector);
}

function assertEdgeExpectation(expectation: EdgeExpectation, what: "edge" | "face" = "edge") {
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
    throw new Error(
      what === "face"
        ? "expect of zero can never hold: a face selection must select at least one face"
        : "expect of zero can never hold: an edge treatment must select at least one edge",
    );
  }
  if (atLeast !== undefined && atMost !== undefined && atLeast > atMost) {
    throw new Error(`expect atLeast ${atLeast} is above atMost ${atMost}, which nothing can satisfy`);
  }
  if (count !== undefined && ((atLeast !== undefined && count < atLeast) || (atMost !== undefined && count > atMost))) {
    throw new Error(`expect count ${count} is outside atLeast ${atLeast ?? 0} to atMost ${atMost ?? "any"}`);
  }
}

const SMOOTH_REACH = { least: 1.25, usual: 1.53, most: 2 };

/** What `smooth(radius, options)` writes in the graph. Scripts of before 2027 may pass a fillet's options here. */
function smoothRecipe(radius: number, options: SmoothOptions = {}): FilletRecipe {
  const unknown = isQuery(options) ? Object.keys(options).filter((key) => !["reach", "corner", "continuity"].includes(key)) : ["that"];
  if (unknown.length) {
    throw new Error(`smooth takes { reach } after the radius; ${unknown.join(", ")} is not an option. smooth(${radius}) alone is the usual one`);
  }
  return { ...options, continuity: "curvature" };
}

function assertFilletOptions(options?: FilletRecipe) {
  if (!options) return;
  if (options.reach !== undefined) {
    const { least, usual, most } = SMOOTH_REACH;
    if (options.continuity !== "curvature") {
      throw new Error("a fillet is an arc and has no reach; write .edges(selector).smooth(radius, { reach }) for a curve that eases in");
    }
    if (!(options.reach >= least && options.reach <= most)) {
      throw new Error(
        `smooth's reach is ${least} to ${most}, how many radii from a square edge the curve starts; got ${describeArgument(options.reach)}. Leave it out for ${usual}`,
      );
    }
  }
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
  if (options.corner && options.corner !== "chamfer" && options.corner !== "miter" && options.corner !== "blend") {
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

function chamferFields(options?: ChamferOptions): { recipe?: { corner: string }; unequal?: Omit<ChamferOptions, "corner"> } {
  if (!options) return {};
  const { corner, ...legs } = options;
  return {
    recipe: corner ? { corner } : undefined,
    unequal: legs.face !== undefined ? legs : undefined,
  };
}

function isChamferOptions(value: unknown): value is ChamferOptions {
  return isQuery(value) && ["corner", "face", "other", "angle"].some((key) => key in value);
}

interface FaceSelectionState {
  owner: Shape;
  selector: FaceSelector;
  expectation?: EdgeExpectation;
}

const faceStates = new WeakMap<FaceSelection, FaceSelectionState>();

function faceSelectionData(selection: FaceSelection): FaceSelectionState {
  return faceStates.get(selection)!;
}

/**
 * A selected set of B-rep faces, ready to resolve into a placement frame with
 * `.frame()`, open in `.shell(t, { open })`, or traverse to its bordering edges
 * with `.edges(...)`.
 */
export class FaceSelection {
  /** @internal */
  constructor(owner: Shape, selector: FaceSelector, expectation?: EdgeExpectation) {
    faceStates.set(this, { owner, selector, expectation });
  }

  /**
   * Require this face selector to resolve to `count` (or `atLeast`/`atMost`)
   * faces, failing aloud if the part's topology changes.
   */
  expect(expectation: EdgeExpectation): FaceSelection {
    assertEdgeExpectation(expectation, "face");
    const state = faceStates.get(this)!;
    return new FaceSelection(state.owner, state.selector, expectation);
  }

  /**
   * A kernel-resolved `Frame` sitting on this face's exact centroid with `z`
   * pointing outward along its surface normal (and `x` level to the right,
   * `y` up the face, matching `shape.face()`).
   *
   * - Requires the face selector to match exactly 1 face in the kernel; 0 or
   *   multiple matches fail aloud listing the matched faces.
   * - Chain `.at()`, `.edge()`, `.tilt()`, `.turn()`, `.flip()`, `.over()`,
   *   `.facing()`, or `.reach()` directly, and pass to `.in()`, `.mate()`,
   *   `.anchor()`, or a selector's `in:` frame.
   *
   * @example
   *     const pocket = box(40, 30, 10).cut(box(30, 20, 6).at(0, 0, 4).tag("pocket"));
   *     const floor = pocket.faces({ on: "pocket", facing: "+z" }).frame();
   *     return pocket.union(cylinder(4, 5).in(floor, "bottom"));
   */
  frame(): Frame {
    const state = faceStates.get(this)!;
    const exp = state.expectation;
    if (exp && ((exp.count !== undefined && exp.count !== 1) || (exp.atLeast !== undefined && exp.atLeast > 1))) {
      throw new Error(
        `frame() resolves a single face, and this face selection expects ${describeArgument(exp)}; narrow the selector to 1 face.`,
      );
    }
    return makeSymbolicFrame({
      kind: "of_face",
      shape: state.owner,
      selector: state.selector,
      ...(exp ? { expect: exp } : {}),
    });
  }

  /**
   * Traverse from the selected face(s) to their bordering logical edges,
   * optionally narrowed by an edge query.
   *
   * - Omit the argument to select every edge bordering the selected face(s).
   * - Pass an `EdgeQuery` to filter or reduce among those edges (e.g.
   *   `{ curve: "circle", role: "hole" }` for hole rims on that face).
   * - Any `.expect(...)` on this face selection is still checked on the build.
   *
   * @example
   *     const deck = frame(0, 0, 10).tilt(12, "-y");
   *     const slab = box(40, 30, 6).in(deck, "bottom").tag("deck");
   *     return slab.faces({ on: "deck", facing: deck.z }).expect({ count: 1 }).edges().expect({ count: 4 }).chamfer(0.5);
   */
  edges(selector?: EdgeSelector): EdgeSelection {
    const state = faceStates.get(this)!;
    const edgeFilter =
      selector === undefined
        ? undefined
        : normalizeEdgeSelector(selector, "faces().edges()", (s) => `.edges(${s})`);
    const wire: Record<string, unknown> = {
      faces: state.selector,
      ...(state.expectation ? { expectFaces: state.expectation } : {}),
      ...(edgeFilter !== undefined ? { edges: edgeFilter } : {}),
    };
    return new EdgeSelection(state.owner, wire as unknown as EdgeSelector);
  }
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
   * Require this selector to resolve to `count` (or `atLeast`/`atMost`) edges.
   *
   * Turns a topology edit that changes the target set into a clear build error
   * instead of silently treating a different set of edges.
   */
  expect(expectation: EdgeExpectation): EdgeSelection {
    assertEdgeExpectation(expectation);
    return new EdgeSelection(this.owner, this.selector, expectation);
  }

  /**
   * Round the selected logical edges by `radius` millimetres.
   *
   * - Combine multiple edge groups with `{ any: [...] }` to fillet them in one
   *   rolling-ball pass with a shared corner patch.
   * - A fillet whose stripe runs over a hole cut before it is built before
   *   that cut, and the cut made again through it.
   */
  fillet(radius: number, options?: FilletOptions): Shape {
    return this.owner.fillet(radius, this.selector, this.expectation, options, treatmentSource("fillet"));
  }

  /**
   * Bevel the selected edges: `distance` mm back along both faces of each,
   * or with `{ face, other }` / `{ face, angle }` for unequal legs.
   *
   * - `{ face: "-z", other: 0.4 }`: `distance` lies on the face whose outward
   *   normal is `-z`, `0.4` mm on each edge's other face.
   * - `face` may be `{ on: tag }` for a tagged face.
   *
   * @example
   *     return box(40, 30, 10).edges({ facing: "-z" }).chamfer(1.2, { face: "-z", other: 0.4 });
   *
   * @remarks
   * Both legs are measured on the built solid and a bevel that is not the one
   * asked for is refused. OpenCASCADE gives a chain of tangent edges one bevel,
   * so `face` must name the same side of the whole chain.
   */
  chamfer(distance: number, options?: ChamferOptions): Shape {
    return this.owner.chamfer(distance, this.selector, this.expectation, options, treatmentSource("chamfer"));
  }

  /**
   * Round the selected edges as an iPhone corner is: a squircle, curvature-continuous (G2).
   *
   * - `smooth(4)` looks as round as `fillet(4)` and eases in from further out:
   *   1.53 × the radius from a square edge, so 6.12 mm of each flat side.
   * - Every edge must run face to face: three or more selected edges meeting
   *   at a corner are refused; `fillet()` those.
   *
   * @example return box(40, 30, 10).edges({ parallel: "z" }).expect({ count: 4 }).smooth(4);
   *
   * @remarks
   * The step in curvature where the blend meets each face is measured on every
   * built solid and is the reply's `curvature_jump_per_mm`.
   */
  smooth(radius: number, options?: SmoothOptions): Shape {
    return this.owner.fillet(radius, this.selector, this.expectation, smoothRecipe(radius, options), treatmentSource("smooth"));
  }

  /** @internal What `smooth` was also called; scripts that say so still build. */
  squircle(radius: number, options?: SmoothOptions): Shape {
    return this.owner.fillet(radius, this.selector, this.expectation, smoothRecipe(radius, options), treatmentSource("squircle"));
  }

  /**
   * A new surface filling the closed loop of free edges selected: Fusion's Patch.
   *
   * - Select with `{ role: "boundary" }`, narrowed by `at`, `band`, or `on`.
   * - Returns the patch alone; `stitchSurfaces(surface, patch)` joins it.
   * - `tangent: true` makes the fill meet its neighbours smoothly.
   *
   * @example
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
      ([child], visit) => ({
        op: "patch",
        child,
        selector: serializeSelectorValue(selector, visit),
        ...(expect ? { expect } : {}),
        ...(tangent ? { tangent } : {}),
      }),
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

  /** Require this selector to resolve to `count` (or `atLeast`/`atMost`) corner vertices. */
  expect(expectation: EdgeExpectation): VertexSelection {
    assertEdgeExpectation(expectation);
    return new VertexSelection(this.owner, this.selector, expectation);
  }

  /** Round every incident edge at the selected corner vertices. */
  fillet(radius: number, options?: FilletOptions): Shape {
    return this.owner.filletVertices(radius, this.selector, this.expectation, options, treatmentSource("fillet"));
  }

  /** Bevel every incident edge at the selected corner vertices. */
  chamfer(distance: number, options?: ChamferOptions): Shape {
    return this.owner.chamferVertices(distance, this.selector, this.expectation, options, treatmentSource("chamfer"));
  }
}

function fullHex(name: string, color: string | undefined): string {
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color ?? "")?.[1];
  if (!hex) {
    throw new Error(`material ${name} ${JSON.stringify(color)} is not a hex colour; write it as "#c83c32" or "#c33"`);
  }
  return `#${(hex.length === 3 ? [...hex].map((c) => c + c).join("") : hex).toLowerCase()}`;
}

export {
  assertChamferOptions,
  assertEdgeExpectation,
  assertEdgeSelector,
  assertFilletOptions,
  assertTreatmentSelector,
  assertVertexSelector,
  axisVector,
  chamferFields,
  describeArgument,
  faceSelectionData,
  fullHex,
  isChamferOptions,
  normalizeFaceSelector,
  sizeFirst,
  treatmentSource,
};
