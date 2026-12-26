/**
 * The selector grammar and query-object validator, parsed in the editor.
 *
 * This is a deliberate second implementation of
 * `crates/parcad-core/src/selectors.rs` + `selector_validate.rs`. Neither
 * implementation is the specification: `eval/selectors.json` is, and
 * `selectors.test.ts` and the Rust `agrees_with_the_shared_*_corpus` tests
 * both run against it.
 */

export type Axis = "X" | "Y" | "Z";

export type TermKind = "max" | "min" | "parallel";

/** One test in a compact selector: `>Z` is max Z, `<Y` min Y, `|X` parallel to X. */
export interface EdgeSelectorTerm {
  kind: TermKind;
  axis: Axis;
}

/** A parsed term and the range of the authored string it came from. */
export interface SpannedTerm extends EdgeSelectorTerm {
  /** Offset of the term within the selector string, not within the document. */
  from: number;
  to: number;
}

/**
 * A rejected selector, carrying the range of the text to blame.
 *
 * `from`/`to` are relative to the selector string, so an editor adds the
 * position of the opening quote to get a document range.
 */
export class SelectorSyntaxError extends Error {
  constructor(
    message: string,
    readonly from: number,
    readonly to: number,
  ) {
    super(message);
    this.name = "SelectorSyntaxError";
  }
}

/** The canonical source form of a term, as recorded in the shared corpus. */
export function termSource(term: EdgeSelectorTerm): string {
  return `${{ max: ">", min: "<", parallel: "|" }[term.kind]}${term.axis}`;
}

/** Parse a compact edge selector, or throw a {@link SelectorSyntaxError}. */
export function parseEdgeSelector(source: string): SpannedTerm[] {
  const leading = source.length - source.trimStart().length;
  const trimmed = source.trim();
  if (!trimmed) {
    throw new SelectorSyntaxError(
      "edge selector is empty; use a term such as >Z or |X",
      0,
      source.length,
    );
  }
  const terms: SpannedTerm[] = [];
  for (let at = 0; ; ) {
    const found = trimmed.indexOf(" and ", at);
    const end = found < 0 ? trimmed.length : found;
    terms.push(parseTerm(trimmed.slice(at, end), leading + at, leading + end));
    if (found < 0) return terms;
    at = found + " and ".length;
  }
}

/** Parse a compact vertex selector, or throw a {@link SelectorSyntaxError}. */
export function parseVertexSelector(source: string): SpannedTerm[] {
  const terms = parseEdgeSelector(source);
  const parallel = terms.find((term) => term.kind === "parallel");
  if (parallel) {
    throw new SelectorSyntaxError(
      "vertex selectors use only >X or <X extrema; |X applies to edges",
      parallel.from,
      parallel.to,
    );
  }
  return terms;
}

/**
 * The sentence a compact-form refusal adds when the author reached for a word
 * the compact form does not have. `wider_language` in `selectors.rs` says it
 * in the same words; `eval/selectors.json` holds the two together.
 */
export function widerLanguage(term: string): string {
  const lower = term.toLowerCase();
  const words = lower.split(/[^a-z]+/);
  const reached = ["not", "or"].some((word) => words.includes(word)) || term.includes("(") || term.includes(")");
  if (!reached) return "";
  return (
    ". The compact form joins terms with `and` only; the query form says the rest: " +
    '{ any: [{ at: { z: "max" } }, { at: { z: "min" } }] } for either, ' +
    '{ dihedral: "convex", not: { parallel: "z" } } for all but. check_selector parses one without building anything'
  );
}

const AXES: Record<string, Axis> = { X: "X", Y: "Y", Z: "Z" };
const KINDS: Record<string, TermKind> = { ">": "max", "<": "min", "|": "parallel" };

function parseTerm(term: string, from: number, to: number): SpannedTerm {
  const quoted = JSON.stringify(term);
  if (term.length !== 2) {
    throw new SelectorSyntaxError(
      `invalid edge-selector term ${quoted}; expected >X, <Y, or |Z (joined with \`and\`)${widerLanguage(term)}`,
      from,
      to,
    );
  }
  const axis = AXES[term[1].toUpperCase()];
  if (!axis) {
    throw new SelectorSyntaxError(
      `invalid edge-selector axis in ${quoted}; expected X, Y, or Z`,
      from,
      to,
    );
  }
  const kind = KINDS[term[0]];
  if (!kind) {
    throw new SelectorSyntaxError(
      `invalid edge-selector term ${quoted}; expected >X, <Y, or |Z${widerLanguage(term)}`,
      from,
      to,
    );
  }
  return { kind, axis, from, to };
}

/** Every key an edge query reads, in the order a refusal lists them. */
export const EDGE_QUERY_KEYS: readonly string[] = [
  "generatedBy",
  "curve",
  "role",
  "facing",
  "adjacentTo",
  "at",
  "band",
  "nearest",
  "in",
  "dihedral",
  "parallel",
  "longerThan",
  "on",
  "between",
  "any",
  "not",
];

/** Every key a face query reads, in the order a refusal lists them. */
export const FACE_QUERY_KEYS: readonly string[] = [
  "surface",
  "facing",
  "parallel",
  "on",
  "at",
  "band",
  "nearest",
  "in",
  "any",
  "not",
];

/** Every key a vertex query reads, in the order a refusal lists them. */
export const VERTEX_QUERY_KEYS: readonly string[] = ["at", "band", "nearest", "in", "any", "not"];

const FACE_NORMALS = ["+x", "-x", "+y", "-y", "+z", "-z"];
const FACE_WORDS = ["top", "bottom", "front", "back", "left", "right"];
const PARALLEL_WORDS = ["x", "y", "z", "+x", "-x", "+y", "-y", "+z", "-z"];
const SURFACE_KINDS = ["plane", "cylinder", "cone", "sphere", "torus", "bspline"];
const FRAME_KEYS = ["origin", "x", "y", "z"];

export type QueryKind = "edge" | "face" | "vertex";

export type Hint = (key: string, value: unknown) => string | undefined;

function kindMeta(kind: QueryKind): [string, readonly string[]] {
  if (kind === "edge") return ["an edge query", EDGE_QUERY_KEYS];
  if (kind === "face") return ["a face query", FACE_QUERY_KEYS];
  return ["a vertex query", VERTEX_QUERY_KEYS];
}

/**
 * Why a query object cannot be read, naming what to write instead, or
 * `undefined` when it can.
 *
 * `check_query_shape` in `selector_validate.rs` is the same check in the same
 * words; `queries` in `eval/selectors.json` hold the two together.
 */
export function queryShapeError(query: Record<string, unknown>, kind: QueryKind): string | undefined {
  const [noun, known] = kindMeta(kind);
  const listing = `Its keys are ${list(known)}.`;
  const named = unknownKeys(query, known, (key, value) => queryKeyHint(key, value, known, kind));
  if (named) return `${noun} ${named}. ${listing}`;
  return (
    atError(query.at) ??
    bandError(query.band) ??
    nearestError(query.nearest) ??
    inFrameError(query.in) ??
    facingError(query.facing) ??
    parallelError(query.parallel) ??
    surfaceError(query.surface) ??
    adjacentToError(query.adjacentTo) ??
    anyError(query.any, kind) ??
    notError(query.not, kind)
  );
}

function notError(not: unknown, kind: QueryKind): string | undefined {
  if (not === undefined || not === null) return undefined;
  const [noun] = kindMeta(kind);
  const example =
    kind === "edge"
      ? 'not: { parallel: "z" }'
      : kind === "face"
        ? 'not: { facing: "-z" }'
        : 'not: { at: { z: "min" } }';
  if (!isObject(not)) {
    return `${noun}'s not is ${render(not)}, where it takes a query of its own, e.g. ${example}`;
  }
  if ("not" in not) {
    return `${noun}'s not holds another not; one level is all there is, and two negations are a positive term — say that instead`;
  }
  if (Object.keys(not).length === 0) {
    return `${noun}'s not is empty, so it would take nothing away; give it a term, e.g. ${example}`;
  }
  return queryShapeError(not, kind);
}

function anyError(any: unknown, kind: QueryKind): string | undefined {
  if (any === undefined || any === null) return undefined;
  const [noun] = kindMeta(kind);
  const example =
    kind === "edge"
      ? 'any: [{ parallel: "x" }, { parallel: "y" }]'
      : kind === "face"
        ? 'any: [{ facing: "+z" }, { facing: "-z" }]'
        : 'any: [{ at: { z: "max" } }, { at: { z: "min" } }]';
  if (!Array.isArray(any)) {
    return `${noun}'s any is ${render(any)}, where it takes a list of queries, e.g. ${example}`;
  }
  if (any.length === 0) {
    return `${noun}'s any is empty; give at least one branch query, e.g. ${example}`;
  }
  for (let i = 0; i < any.length; i++) {
    const item = any[i];
    if (!isObject(item)) {
      return `${noun}'s any[${i}] is ${render(item)}, where each branch must be a query object`;
    }
    if (Object.keys(item).length === 0) {
      return `${noun}'s any[${i}] is empty; give it at least one query term`;
    }
    const err = queryShapeError(item, kind);
    if (err) return err;
  }
  return undefined;
}

export function unknownKeys(object: Record<string, unknown>, known: readonly string[], hint: Hint): string | undefined {
  const unknown = Object.keys(object)
    .filter((key) => !known.includes(key))
    .sort();
  if (unknown.length === 0) return undefined;
  const named = unknown.map((key) => {
    const fix = hint(key, object[key]);
    return fix === undefined ? `"${key}"` : `"${key}" (write ${fix} instead)`;
  });
  return `has no ${unknown.length === 1 ? "key" : "keys"} ${list(named)}`;
}

const SYNONYMS: Record<string, string> = {
  tag: "on",
  tags: "on",
  feature: "on",
  features: "on",
  length: "longerThan",
  minlength: "longerThan",
  surfacekind: "surface",
  surfacetype: "surface",
  along: "parallel",
  axis: "parallel",
  angle: "dihedral",
  convexity: "dihedral",
  frame: "in",
  or: "any",
};

function queryKeyHint(key: string, value: unknown, known: readonly string[], kind: QueryKind): string | undefined {
  const normal = normalize(key);
  const field = known.find((candidate) => normalize(candidate) === normal);
  if (field !== undefined) return spelled(field, value);
  const text = typeof value === "string" ? value : undefined;
  if (["facenormal", "normal"].includes(normal) && known.includes("facing")) {
    return `facing: ${render(text ?? "+z")}`;
  }
  if (["x", "y", "z"].includes(normal)) return `at: { ${normal}: ${render(text ?? "max")} }`;
  if (normal === "top") return 'at: { z: "max" }';
  if (normal === "bottom") return 'at: { z: "min" }';
  if (normal === "count") {
    const count = typeof value === "number" && Number.isInteger(value) && value > 0 ? value : undefined;
    return count === undefined ? ".expect({ count }) on the selection" : `.expect({ count: ${count} }) on the selection`;
  }
  if (normal === "expect") return ".expect({ count }) on the selection";
  if (normal === "type" || normal === "kind") {
    const target = kind === "face" ? "surface" : "curve";
    return known.includes(target) ? spelled(target, value) : undefined;
  }
  const synonym = SYNONYMS[normal];
  return synonym !== undefined && known.includes(synonym) ? spelled(synonym, value) : undefined;
}

function atError(at: unknown): string | undefined {
  if (at === undefined || at === null) return undefined;
  if (!isObject(at)) return `at is an object of axes, e.g. at: { z: "max" }, not ${render(at)}.`;
  const named = unknownKeys(at, ["x", "y", "z"], (key, value) => {
    const normal = normalize(key);
    if (["x", "y", "z"].includes(normal)) return spelled(normal, value);
    if (normal === "top") return 'z: "max"';
    if (normal === "bottom") return 'z: "min"';
    return undefined;
  });
  if (named) return `at ${named}. Its keys are x, y and z, e.g. at: { z: "max" }.`;
  for (const axis of ["x", "y", "z"]) {
    const extreme = at[axis];
    if (extreme === undefined || extreme === null || extreme === "min" || extreme === "max") continue;
    const lower = typeof extreme === "string" ? extreme.toLowerCase() : undefined;
    const fix = lower === "min" || lower === "max" ? ` (write "${lower}" instead)` : "";
    return `at.${axis} must be "min" or "max", not ${render(extreme)}${fix}.`;
  }
  return undefined;
}

function bandError(band: unknown): string | undefined {
  if (band === undefined || band === null) return undefined;
  if (!isObject(band)) return `band is an object of [min, max] ranges, e.g. band: { z: [0, 10] }, not ${render(band)}.`;
  const named = unknownKeys(band, ["x", "y", "z"], (key, value) => {
    const normal = normalize(key);
    return ["x", "y", "z"].includes(normal) ? spelled(normal, value) : undefined;
  });
  if (named) return `band ${named}. Its keys are x, y and z, e.g. band: { z: [0, 10] }.`;
  for (const axis of ["x", "y", "z"]) {
    const range = band[axis];
    if (range === undefined || range === null) continue;
    if (
      !Array.isArray(range) ||
      range.length !== 2 ||
      typeof range[0] !== "number" ||
      typeof range[1] !== "number" ||
      !Number.isFinite(range[0]) ||
      !Number.isFinite(range[1])
    ) {
      return `band.${axis} must be [min, max] in mm, not ${render(range)}.`;
    }
    if (range[0] > range[1]) {
      return `band.${axis} has min ${range[0]} above max ${range[1]}; write [${range[1]}, ${range[0]}] instead.`;
    }
  }
  return undefined;
}

function nearestError(nearest: unknown): string | undefined {
  if (nearest === undefined || nearest === null) return undefined;
  if (vec3From(nearest)) return undefined;
  return `nearest must be a point [x, y, z] in mm, not ${render(nearest)}.`;
}

function inFrameError(frame: unknown): string | undefined {
  if (frame === undefined || frame === null) return undefined;
  if (!isObject(frame)) {
    return `in must be a Frame (from frame(), shape.frame() or shape.face()), not ${render(frame)}.`;
  }
  if ("local" in frame) {
    return "in takes a world Frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local).";
  }
  if (typeof frame.kind === "string") {
    if (["world", "of_face", "anchor", "shape_frame", "transform"].includes(frame.kind)) return undefined;
    return `in frame has unknown kind ${render(frame.kind)}.`;
  }
  const named = unknownKeys(frame, FRAME_KEYS, (key, value) => {
    const normal = normalize(key);
    const field = FRAME_KEYS.find((f) => normalize(f) === normal);
    return field === undefined ? undefined : spelled(field, value);
  });
  if (named) return `in ${named}. A frame has origin, x, y and z.`;
  const origin = vec3From(frame.origin);
  const x = vec3From(frame.x);
  const y = vec3From(frame.y);
  const z = vec3From(frame.z);
  if (!origin || !x || !y || !z) {
    return "in must be an orthonormal Frame with finite origin, x, y and z vectors.";
  }
  if (!isOrthonormal(x, y, z)) {
    return "in must be an orthonormal Frame with unit x, y and z axes.";
  }
  return undefined;
}

function facingError(facing: unknown): string | undefined {
  if (facing === undefined || facing === null) return undefined;
  if (typeof facing === "string" && (FACE_NORMALS.includes(facing) || FACE_WORDS.includes(facing))) return undefined;
  if (Array.isArray(facing)) {
    return nonZeroVec3(facing)
      ? undefined
      : `facing vector must be three finite numbers [x, y, z] with non-zero length, not ${render(facing)}.`;
  }
  if (isObject(facing) && "frame" in facing && "axis" in facing) {
    return frameAxisObjError(facing, "facing");
  }
  const meant = typeof facing === "string" ? looseFacing(facing) : undefined;
  const fix = meant === undefined ? "" : ` (write "${meant}" instead)`;
  return `facing must be "+x", "-x", "+y", "-y", "+z", "-z", "top", "bottom", "front", "back", "left", "right" or a non-zero [x, y, z] vector, not ${render(facing)}${fix}.`;
}

function parallelError(parallel: unknown): string | undefined {
  if (parallel === undefined || parallel === null) return undefined;
  if (typeof parallel === "string" && PARALLEL_WORDS.includes(parallel)) return undefined;
  if (Array.isArray(parallel)) {
    return nonZeroVec3(parallel)
      ? undefined
      : `parallel vector must be three finite numbers [x, y, z] with non-zero length, not ${render(parallel)}.`;
  }
  if (isObject(parallel) && "frame" in parallel && "axis" in parallel) {
    return frameAxisObjError(parallel, "parallel");
  }
  const lower = typeof parallel === "string" ? parallel.toLowerCase() : undefined;
  const fix = lower !== undefined && PARALLEL_WORDS.includes(lower) ? ` (write "${lower}" instead)` : "";
  return `parallel must be "x", "y", "z", a signed axis ("+z"), or a non-zero [x, y, z] vector, not ${render(parallel)}${fix}.`;
}

function frameAxisObjError(obj: Record<string, unknown>, field: string): string | undefined {
  if (Object.keys(obj).length !== 2) return `${field} frame axis takes only frame and axis.`;
  const fErr = inFrameError(obj.frame);
  if (fErr) return fErr;
  if (typeof obj.axis === "string" && FACE_NORMALS.includes(obj.axis)) return undefined;
  return `${field}.axis must be "+x", "-x", "+y", "-y", "+z" or "-z", not ${render(obj.axis)}.`;
}

function surfaceError(surface: unknown): string | undefined {
  if (surface === undefined || surface === null) return undefined;
  if (typeof surface === "string" && SURFACE_KINDS.includes(surface)) return undefined;
  const meant = typeof surface === "string" ? looseSurface(surface) : undefined;
  const fix = meant === undefined ? "" : ` (write "${meant}" instead)`;
  return `surface must be "plane", "cylinder", "cone", "sphere", "torus" or "bspline", not ${render(surface)}${fix}.`;
}

function adjacentToError(adjacent: unknown): string | undefined {
  if (adjacent === undefined || adjacent === null) return undefined;
  if (!isObject(adjacent)) {
    const normal = (typeof adjacent === "string" ? faceNormal(adjacent) : undefined) ?? "+z";
    return `adjacentTo is an object, e.g. adjacentTo: { faceNormal: "${normal}" }, not ${render(adjacent)}.`;
  }
  const named = unknownKeys(adjacent, ["faceNormal"], (key, value) =>
    ["facenormal", "normal", "facing"].includes(normalize(key)) ? spelled("faceNormal", value) : undefined,
  );
  if (named) {
    return `adjacentTo ${named}. Its only key is faceNormal, e.g. adjacentTo: { faceNormal: "+z" }.`;
  }
  const normal = adjacent.faceNormal;
  if (normal === undefined || normal === null) {
    return 'adjacentTo needs faceNormal, e.g. adjacentTo: { faceNormal: "+z" }.';
  }
  if (typeof normal === "string" && FACE_NORMALS.includes(normal)) return undefined;
  const meant = typeof normal === "string" ? faceNormal(normal) : undefined;
  const fix = meant === undefined ? "" : ` (write "${meant}" instead)`;
  return `adjacentTo.faceNormal must be "+x", "-x", "+y", "-y", "+z" or "-z", not ${render(normal)}${fix}.`;
}

function vec3From(value: unknown): [number, number, number] | undefined {
  if (!Array.isArray(value) || value.length !== 3) return undefined;
  if (!value.every((n) => typeof n === "number" && Number.isFinite(n))) return undefined;
  return [value[0], value[1], value[2]];
}

function nonZeroVec3(value: unknown): [number, number, number] | undefined {
  const v = vec3From(value);
  if (!v) return undefined;
  return v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 1e-18 ? v : undefined;
}

function isOrthonormal(x: [number, number, number], y: [number, number, number], z: [number, number, number]): boolean {
  const dot = (a: [number, number, number], b: [number, number, number]) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const unit = (v: [number, number, number]) => Math.abs(dot(v, v) - 1) <= 1e-3;
  const ortho = (a: [number, number, number], b: [number, number, number]) => Math.abs(dot(a, b)) <= 1e-3;
  return unit(x) && unit(y) && unit(z) && ortho(x, y) && ortho(y, z) && ortho(z, x);
}

function faceNormal(written: string): string | undefined {
  const lower = written.toLowerCase();
  const signed = lower.length === 1 ? `+${lower}` : lower;
  return FACE_NORMALS.find((normal) => normal === signed);
}

function looseFacing(written: string): string | undefined {
  const lower = written.toLowerCase();
  if (FACE_WORDS.includes(lower)) return lower;
  return faceNormal(written);
}

function looseSurface(written: string): string | undefined {
  const lower = normalize(written);
  if (SURFACE_KINDS.includes(lower)) return lower;
  const aliases: Record<string, string> = {
    flat: "plane",
    planar: "plane",
    cylindrical: "cylinder",
    cyl: "cylinder",
    conical: "cone",
    spherical: "sphere",
    toroidal: "torus",
    spline: "bspline",
    nurbs: "bspline",
    bezier: "bspline",
    freeform: "bspline",
  };
  return aliases[lower];
}

/** The key a hint names, with the value the author wrote when it is a string or a whole number: `on: "lip"`. */
export function spelled(key: string, value: unknown): string {
  return typeof value === "string" || Number.isSafeInteger(value) ? `${key}: ${render(value)}` : key;
}

/** A key as a person might have meant it: `generated_by` is `generatedby`. */
export function normalize(key: string): string {
  return key.replace(/[_\- ]/g, "").toLowerCase();
}

/** `a`, `a and b`, `a, b and c`. */
export function list(items: readonly string[]): string {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function render(value: unknown): string {
  return JSON.stringify(value) ?? String(value);
}
