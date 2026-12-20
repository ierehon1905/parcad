/**
 * The parcad modelling language.
 *
 * - Millimetres. Every primitive is centred on the origin; place it with
 *   `.at(x, y, z)`.
 * - Shapes are values: reusing one reuses the node.
 * - A script returns one shape, or named bodies, `return { base, lid }`,
 *   which are measured apart and against each other and never fused.
 *   Selectors, tags and treatments work inside one body.
 * - `checks: [...]` beside the bodies is a list of rules the build must
 *   hold, judged on every build and reported first; see `Check`.
 * - A shape may be a *surface*: faces with no inside and free edges where it
 *   ends. It reports area and free edges instead of a volume; booleans,
 *   fillets, wall thickness and STL refuse it until `.thicken(t)` makes it a
 *   solid. See `surfaceLoft`.
 * - A large part may keep shared code in files beside `part.js`: `export` it
 *   from `lib.js`, then `import { slab } from "./lib.js"` in part.js. A file
 *   imports only files below it, never one that imports it back.
 *
 *     const hole = cylinder(3, 40);
 *     return box(60, 30, 6).cut(hole.at(20, 0, 0), hole.at(-20, 0, 0));
 *
 * @remarks
 * A script builds a description of intent; no geometry is computed in
 * JavaScript. `build()` flattens it to the JSON graph the Rust core evaluates,
 * which is what lets a script outlive a change of kernel. The report measures
 * each body by name and every pair (`clear` by how much, `interfering` by how
 * many mm³); STEP writes one solid per body and STL all of them into one file.
 * Nothing joins one body to another: each sits where its script placed it.
 * Surfaces are Fusion's surface workspace: `surfaceLoft`, `surfaceExtrude`,
 * `surfaceRevolve` and `surfaceSweep` make one; `trim`, `split`,
 * `offsetSurface`, `patch` and `stitchSurfaces` edit and join them; STEP
 * carries one exactly, and named bodies may mix solids and surfaces.
 */

import { FONT, GLYPHS, KERNING, MISSING } from "./glyphs";
import { apply as applyAffine, isSimilarity, readSvg } from "./svg-file";
import { isObject, list, normalize, parseEdgeSelector, parseVertexSelector, queryShapeError, render, spelled, unknownKeys } from "./selectors";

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

/**
 * A source transform normally supplies this location explicitly. The stack is
 * only a fallback for callers outside the editor, where it may not be portable
 * across JavaScript engines. This is inspection metadata only: it never enters
 * the persisted intent graph or the geometry kernel.
 */
let activeTreatmentSource: SourceLocation | undefined;

/** @internal Wraps an editor treatment call with its syntax-derived location. */
export function __parcadTreatmentSource<T>(source: SourceLocation, run: () => T): T {
  const previous = activeTreatmentSource;
  activeTreatmentSource = source;
  try {
    return run();
  } finally {
    activeTreatmentSource = previous;
  }
}

/**
 * @internal Which of parcad's names a script declared as its own, proved by
 * compiling it: every export is a parameter of every script, so a script that
 * only fails to parse with a name among its parameters is one that declares
 * that name. Nothing is read off the text. Empty when the script parses, or
 * fails for a reason of its own.
 */
/**
 * What this part is for: the requirement every build is judged against. It
 * never refuses a save.
 *
 * - `envelope` is `[x, y, z]` in mm, judged in the best of six orientations.
 * - `budgetCm3` is plastic in cm³; `printer` a bed name from `BEDS`.
 * - `overhangFromBedDeg`: the angle from the bed their printer prints
 *   without support, 45 without it.
 * - `asymmetric`: why an unmirrored pair of holes is meant.
 * - `material`: a name, or `{ name, strainAtYieldPct | strainAtBreakPct,
 *   source }` for press fits; `fitsTestPrinted: true` settles them.
 * - `holeFits`, `holesPrintSmallerByMm`, `drawHolesLarger`: see `holeDiameter`.
 * - All are the user's word, never written to clear a flag.
 *
 * @example
 *     brief({ envelope: [95, 70, 16], budgetCm3: 12, holds: ["3 × 2€"] });
 *     return box(90, 60, 12).cut(box(80, 50, 10).at(0, 0, 2));
 *
 * @remarks
 * Every reply carries a `brief` key — with none declared it says the part's
 * size and volume are measured against nothing, which is the whole nudge;
 * a script with a `size` check is told that check holds the size instead.
 * A brief is a sentence in the place a reader meets first, never a door.
 *
 * The coin-holder session (docs/COIN_HOLDER_REVIEW.md, Appendix C §1) built
 * five designs against "pocket", a word in the first user turn that no reply
 * ever compared anything to: the first build was 97 × 56 × 20 mm and every
 * number in its report was green. Two of that session's six user turns were
 * corrections of a requirement the part did not carry. parcad already held a
 * part's units so a file could not be misread and held nothing about what
 * the part was for.
 */
export function brief(declared: Brief): void {
  if (!isObject(declared)) {
    throw new Error(`brief() takes an object such as { envelope: [95, 70, 16] }; got ${describeArgument(declared)}`);
  }
  const named = unknownKeys(declared, BRIEF_KEYS, (key, value) => {
    const normal = key.replace(/[_\- ]/g, "").toLowerCase();
    const own = BRIEF_KEYS.find((known) => known.toLowerCase() === normal);
    if (own !== undefined) return spelled(own, value);
    const synonym = BRIEF_SYNONYMS[normal];
    // An angle under another name may be in another convention, so its number is not carried over.
    if (synonym === "overhangFromBedDeg") return "overhangFromBedDeg, measured from the bed,";
    return synonym === undefined ? undefined : spelled(synonym, value);
  });
  if (named) throw new Error(`brief() ${named}. A brief's keys are ${list(BRIEF_KEYS)}.`);
  const envelope = declared.envelope;
  if (envelope !== undefined) {
    if (!Array.isArray(envelope) || envelope.length !== 3 || !envelope.every((d) => typeof d === "number" && d > 0 && Number.isFinite(d))) {
      throw new Error(`brief() envelope is [x, y, z] in mm, each above zero; got ${describeArgument(envelope)}`);
    }
  }
  if (declared.budgetCm3 !== undefined && !(typeof declared.budgetCm3 === "number" && declared.budgetCm3 > 0 && Number.isFinite(declared.budgetCm3))) {
    throw new Error(`brief() budgetCm3 is a volume in cm³, above zero; got ${describeArgument(declared.budgetCm3)}`);
  }
  if (declared.holds !== undefined && !(Array.isArray(declared.holds) && declared.holds.every((h) => typeof h === "string"))) {
    throw new Error(`brief() holds is a list of strings, what the part holds in your own words; got ${describeArgument(declared.holds)}`);
  }
  const angle = declared.overhangFromBedDeg;
  if (angle !== undefined && !(typeof angle === "number" && angle > 0 && angle < 90)) {
    throw new Error(`brief() overhangFromBedDeg is ${OVERHANG_FROM_RULE}; got ${describeArgument(angle)}`);
  }
  if (declared.asymmetric !== undefined && !(typeof declared.asymmetric === "string" && declared.asymmetric.trim() !== "")) {
    throw new Error(`brief() asymmetric is the user's reason an unmirrored pair is meant, in words; got ${describeArgument(declared.asymmetric)}`);
  }
  for (const key of ["gesture", "printer"] as const) {
    if (declared[key] !== undefined && typeof declared[key] !== "string") {
      throw new Error(`brief() ${key} is a string; got ${describeArgument(declared[key])}`);
    }
  }
  checkMaterial(declared.material);
  const holes = declared.holesPrintSmallerByMm;
  if (holes !== undefined && !(typeof holes === "number" && holes > -1 && holes < 2)) {
    throw new Error(`brief() holesPrintSmallerByMm is ${HOLES_RULE}; got ${describeArgument(holes)}`);
  }
  if (declared.fitsTestPrinted !== undefined && typeof declared.fitsTestPrinted !== "boolean") {
    throw new Error(`brief() fitsTestPrinted is true or false, the user's word; got ${describeArgument(declared.fitsTestPrinted)}`);
  }
  checkHoleFits(declared.holeFits);
  if (declared.drawHolesLarger !== undefined && typeof declared.drawHolesLarger !== "boolean") {
    throw new Error(`brief() drawHolesLarger is true or false: true draws the hole helpers' holes larger by holesPrintSmallerByMm; got ${describeArgument(declared.drawHolesLarger)}`);
  }
  if (declared.drawHolesLarger && holes === undefined) {
    throw new Error("brief() drawHolesLarger: true draws the hole helpers' holes larger by holesPrintSmallerByMm, which this brief does not state; state it, the user's number, or leave drawHolesLarger out");
  }
  if (Object.keys(declared).length === 0) {
    throw new Error(
      `brief() was given nothing to judge the part against; its keys are ${list(BRIEF_KEYS)}, and envelope is the one that catches "that's too big"`,
    );
  }
  // What the hole helpers read is spent in the script: the graph carries the
  // diameters it came to, and stays one any host reads.
  const { holeFits: _fits, drawHolesLarger: _larger, ...judged } = declared;
  declaredBrief = Object.keys(judged).length ? judged : undefined;
  const calibration = holeCalibrationOf(declared);
  const frame = importing[importing.length - 1];
  if (frame) frame.holes = calibration;
  else briefHoles = calibration;
  checkHolesSizedBy(calibration, frame);
}

/**
 * The most a desktop printer was measured to take off a hole's diameter, mm
 * (Popescu et al., Appl. Sci. 13(1):41, 2023, 0.47 at worst). A pilot is drawn
 * wider than it prints: Bambu Lab draws 2.10 for an M2 screw in PLA.
 */
const MOST_SHRINK_MM = 0.5;

/** The narrowest pilot in that table (Böllhoff 8705, EJOT PT), as a share of d: PE-LD and PP. */
const SELF_TAP_LEAST_OF_D = 0.7;

/** Refuses a `holeFits` that names no known hole, or a diameter that hole could not work at. */
function checkHoleFits(fits: unknown): void {
  if (fits === undefined) return;
  const example = `holeFits: { "M2 self-tap": { diameter: 1.75, because: "coupon, PLA, 2026-12-14" } }`;
  if (!isObject(fits) || Object.keys(fits).length === 0) {
    throw new Error(`brief() ${example}: the diameter that worked on the user's printer for each kind of hole, by its name; got ${describeArgument(fits)}`);
  }
  const seen = new Map<string, string>();
  for (const [key, entry] of Object.entries(fits)) {
    let hole: ReturnType<typeof readHoleName>;
    try {
      hole = readHoleName(key);
    } catch (e) {
      throw new Error(`brief() holeFits: ${messageOf(e)}`);
    }
    const twice = seen.get(hole.name);
    if (twice !== undefined) throw new Error(`brief() holeFits names the ${hole.name} hole twice, as "${twice}" and "${key}"; keep one`);
    seen.set(hole.name, key);
    if (typeof entry === "number") {
      throw new Error(
        `brief() holeFits["${key}"] is ${entry}, a number alone; give how it was found too, "${key}": { diameter: ${entry}, because: "coupon, 2026-12-14" }`,
      );
    }
    if (!isObject(entry)) throw new Error(`brief() holeFits["${key}"] is { diameter, because }; got ${describeArgument(entry)}`);
    const named = unknownKeys(entry, ["diameter", "because"], (k, value) =>
      ["d", "dia", "size", "mm", "drawn"].includes(normalize(k)) ? spelled("diameter", value) : ["source", "why", "from", "note"].includes(normalize(k)) ? spelled("because", value) : undefined,
    );
    if (named) throw new Error(`brief() holeFits["${key}"] ${named}; it is { diameter, because }`);
    const d = entry.diameter;
    if (!(typeof d === "number" && d > 0 && Number.isFinite(d))) {
      throw new Error(`brief() holeFits["${key}"].diameter is the diameter to draw in mm, above zero; got ${describeArgument(d)}`);
    }
    if (!(typeof entry.because === "string" && entry.because.trim())) {
      throw new Error(`brief() holeFits["${key}"] needs because: how the user found ${d} works, "coupon, PLA, 2026-12-14"`);
    }
    const why = holeFitCannotWork(hole.thread, hole.kind, d);
    if (why) throw new Error(`brief() holeFits["${key}"] is Ø${d}: ${why}`);
  }
}

/** Why a drawn diameter cannot work for a kind of hole, or undefined when it can. */
function holeFitCannotWork(thread: string, kind: HoleKind, d: number): string | undefined {
  const size = sizeName(thread);
  const screw = threadDiameter(thread);
  const entry = fastener(thread);
  switch (kind) {
    case "close":
    case "normal":
    case "free":
      return d <= screw ? `an ${size} screw is Ø${screw}, so it would not pass; a clearance is wider than the screw, ${standardHole(thread, kind).nominal} by ISO 273` : undefined;
    case "tap":
    case "self-tap": {
      const least = nearestMicron(SELF_TAP_LEAST_OF_D * screw);
      const widest = nearestMicron(screw + MOST_SHRINK_MM);
      if (d > widest) return `over ${widest}, the Ø${screw} screw plus the most any printer was measured to take off a hole, so its thread would not bite; a pilot is narrower, ${standardHole(thread, kind).nominal} by ${standardHole(thread, kind).standard}`;
      if (d < least) return `under ${least}, 0.7 × d, the narrowest pilot EJOT's table gives any plastic (PE-LD and PP); the screw may split the plastic`;
      return undefined;
    }
    case "counterbore":
      return d <= entry.head ? `an ${size} socket head is Ø${entry.head} (ISO 4762), so it would not go in` : undefined;
    case "countersink":
      return d <= screw ? `an ${size} screw is Ø${screw}, so the countersink would be narrower than its shank` : undefined;
  }
}

function checkMaterial(material: unknown): void {
  if (material === undefined || typeof material === "string") return;
  if (!isObject(material)) throw new Error(`brief() material is ${MATERIAL_RULE}; got ${describeArgument(material)}`);
  const named = unknownKeys(material, ["name", "strainAtYieldPct", "strainAtBreakPct", "source"], () => undefined);
  if (named) throw new Error(`brief() material ${named}. It is ${MATERIAL_RULE}.`);
  if (typeof material.name !== "string" || !material.name.trim() || typeof material.source !== "string" || !material.source.trim()) {
    throw new Error(`brief() material needs its name and the source of its number: ${MATERIAL_RULE}`);
  }
  const strains = [material.strainAtYieldPct, material.strainAtBreakPct].filter((v) => v !== undefined);
  if (strains.length !== 1) throw new Error(`brief() material states one strain, at yield or at break: ${MATERIAL_RULE}`);
  const pct = strains[0];
  if (!(typeof pct === "number" && pct > 0 && pct < 2000)) {
    throw new Error(`brief() material's strain is a percent above 0, as its datasheet prints it; got ${describeArgument(pct)}`);
  }
}

/**
 * A sheet a body is cut from — plywood, MDF, acrylic — for `.made()`, so the
 * print check holds that body to a saw instead of to a printer.
 *
 * - `thickness` is in mm; `material` is prose the reply echoes.
 * - Give each piece of the sheet its own body: one body is one piece.
 * - A sheet body gets no bed fit, overhang or thin-wall flags. It still
 *   fails for a wall under 0.3 mm or an edge sharper than a saw's 45° bevel,
 *   is flagged when it is in several pieces, and stays in `between_bodies`.
 *
 * @example
 *     const ply = sheet(18, { material: "birch plywood" });
 *     const side = box(18, 300, 400).at(-141, 0, 200).made(ply);
 *     const top = box(300, 300, 18).at(0, 0, 409).made(ply);
 *     return { side, top };
 *
 * @remarks
 * The plant shelves of 2026-11 were 18 mm plywood judged as FDM prints: a
 * 256 mm bed, overhangs, and every 45° rip and 40° mitre read as a feather,
 * so a cleat was blunted by 2 mm to quiet the check. docs/SHEET_GOODS.md is
 * the whole design; this is its first step, which only stops the wrong
 * judgement. Nothing here measures the thickness yet.
 */
export function sheet(thickness: number, options: SheetOptions = {}): Process {
  if (!(typeof thickness === "number" && thickness > 0 && Number.isFinite(thickness))) {
    throw new Error(`sheet() takes the sheet's thickness in mm, above zero: sheet(18); got ${describeArgument(thickness)}`);
  }
  if (!isObject(options)) {
    throw new Error(`sheet() takes its options as an object, { material: "birch plywood" }; got ${describeArgument(options)}`);
  }
  const named = unknownKeys(options, SHEET_KEYS, () => undefined);
  if (named) throw new Error(`sheet() ${named}. Its options are ${list(SHEET_KEYS)}.`);
  if (options.material !== undefined && typeof options.material !== "string") {
    throw new Error(`sheet() material is a string, the stock in your own words; got ${describeArgument(options.material)}`);
  }
  return { kind: "sheet", thickness, ...(options.material !== undefined && { material: options.material }) };
}

/** What {@link sheet} takes besides the thickness. */
export interface SheetOptions {
  /** The stock, in your own words: "poplar plywood B/BB". Echoed, never judged. */
  material?: string;
}

/** How a body is made when it is not printed; {@link sheet} makes one. */
export interface Process {
  kind: "sheet";
  /** mm. */
  thickness: number;
  material?: string;
}

const SHEET_KEYS = ["material"];

/** What {@link brief} declares. Every key is optional; an empty brief is refused. */
export interface Brief {
  /** The box the part must fit inside, mm, in any of the six axis orientations. */
  envelope?: [number, number, number];
  /** The plastic it may use, cm³. */
  budgetCm3?: number;
  /** What it holds, in your own words. Prose: the measurement is a `Check`. */
  holds?: string[];
  /** How it is handled — "one hand, thumb only". Prose. */
  gesture?: string;
  /** The machine it is for, a bed name from `BEDS`. */
  printer?: string;
  /**
   * The filament it is for: a name, or the name with one strain its
   * datasheet states and that datasheet's URL as `source`.
   */
  material?: string | { name: string; strainAtYieldPct?: number; strainAtBreakPct?: number; source: string };
  /**
   * How much smaller than drawn the user's printer makes a hole, on the
   * diameter, mm; negative when larger. Their word, from a coupon or slicer.
   * Press fits are judged with it; it draws nothing larger by itself.
   */
  holesPrintSmallerByMm?: number;
  /**
   * Draw the hole helpers' holes larger by `holesPrintSmallerByMm`, except
   * the ones `holeFits` gives a tested diameter. Leave it out of a part that
   * already adds the number by hand.
   */
  drawHolesLarger?: boolean;
  /** The user's word that a test print has settled the press fits. */
  fitsTestPrinted?: boolean;
  /**
   * The diameter that worked on the user's printer for a kind of hole, by its
   * name ("M2 self-tap", "M3 counterbore"), with how it was found. Every hole
   * helper sizing that hole draws it as it is, with nothing added.
   */
  holeFits?: Record<string, HoleFitEntry>;
  /**
   * The angle from the bed the user's printer prints without support,
   * degrees: 0 a flat ceiling, 90 a vertical wall; a face under it is
   * overhang. The user's word about their printer; without it, 45.
   */
  overhangFromBedDeg?: number;
  /**
   * Why a pair of alike holes stands unmirrored, in the user's words. With
   * it the `symmetry` verdict is stated instead of flagged.
   */
  asymmetric?: string;
}

const BRIEF_KEYS = [
  "envelope",
  "budgetCm3",
  "holds",
  "gesture",
  "printer",
  "material",
  "overhangFromBedDeg",
  "asymmetric",
  "holesPrintSmallerByMm",
  "drawHolesLarger",
  "holeFits",
  "fitsTestPrinted",
];
/** What a stated `material` takes; `MATERIAL_RULE` in `parcad-core`'s brief.rs says the same. */
const MATERIAL_RULE =
  "{ name, strainAtYieldPct or strainAtBreakPct, source }, the strain in percent from the filament's datasheet and its URL, or a name alone";
/** What `holesPrintSmallerByMm` takes; `HOLES_RULE` in `parcad-core`'s brief.rs says the same. */
const HOLES_RULE =
  "how much smaller than drawn the user's printer makes a hole, on the diameter, in mm, from a test coupon or their slicer's hole compensation: under 2, negative when holes print larger";
/** What `overhangFromBedDeg` takes; `OVERHANG_FROM_RULE` in `parcad-core`'s brief.rs says the same. */
const OVERHANG_FROM_RULE =
  "the angle from the bed the user's printer prints without support, above 0 and under 90: 0 is a flat ceiling, 90 a vertical wall, Bambu Studio's default is 30; a slicer that measures from the vertical, as Cura's support overhang angle does, means 90 less its number";
const BRIEF_SYNONYMS: Record<string, string> = {
  budget: "budgetCm3",
  budgetcm: "budgetCm3",
  budgetmm3: "budgetCm3",
  volume: "budgetCm3",
  maxvolume: "budgetCm3",
  plastic: "budgetCm3",
  size: "envelope",
  maxsize: "envelope",
  fitsin: "envelope",
  bounds: "envelope",
  pocket: "envelope",
  holding: "holds",
  for: "holds",
  filament: "material",
  overhang: "overhangFromBedDeg",
  overhangdeg: "overhangFromBedDeg",
  overhangangle: "overhangFromBedDeg",
  overhangthreshold: "overhangFromBedDeg",
  maxoverhang: "overhangFromBedDeg",
  supportangle: "overhangFromBedDeg",
  supportthreshold: "overhangFromBedDeg",
  thresholdangle: "overhangFromBedDeg",
  asymmetry: "asymmetric",
  asymmetrical: "asymmetric",
  unmirrored: "asymmetric",
  notmirrored: "asymmetric",
  holeshrink: "holesPrintSmallerByMm",
  holeundersize: "holesPrintSmallerByMm",
  holesundersize: "holesPrintSmallerByMm",
  drawlarger: "drawHolesLarger",
  compensateholes: "drawHolesLarger",
  holefit: "holeFits",
  holesizes: "holeFits",
  testedholes: "holeFits",
  holecalibration: "holeFits",
  fitstested: "fitsTestPrinted",
  testprinted: "fitsTestPrinted",
};

let declaredBrief: Brief | undefined;

/** Notes cap: past these the rest are counted, not kept. */
const NOTES_MAX = 40;
const NOTES_MAX_CHARS = 2000;
let notes: { label: string; value: number | string | number[] }[] = [];
let notesChars = 0;
let notesDropped = 0;

/**
 * Report a value the script computed. It appears in the reply's `notes`,
 * marked "from the script, not measured", and changes nothing about the
 * part.
 *
 * - `value` is a number, a string or a list of numbers; `label` names it.
 * - A note is what the script asked for or worked out, never what was
 *   built: quote a measurement for anything that can be measured.
 * - At most 40 notes and 2000 characters; the rest are counted as
 *   `dropped`.
 *
 * @example
 *     const mouth = 23.25 + 0.5;
 *     note("mouth 2€", mouth);
 *     return box(mouth + 4, 30, 10).cut(box(mouth, 30, 8).at(0, 0, 1));
 *
 * @remarks
 * The coin-holder session (docs/COIN_HOLDER_REVIEW.md, §2.6) encoded a
 * string's character count into a body's Y coordinate to read a number its
 * own script had computed, because nothing else came out of the sandbox.
 * This is that channel, capped so it cannot carry the script back out, and
 * segregated in the reply so a requested number is never read as a measured
 * one.
 */
export function note(label: string, value: number | string | number[]): void {
  if (typeof label !== "string" || !label.trim()) {
    throw new Error(`note() takes a label first, a short name for the value; got ${describeArgument(label)}`);
  }
  const ok =
    (typeof value === "number" && Number.isFinite(value)) ||
    typeof value === "string" ||
    (Array.isArray(value) && value.every((v) => typeof v === "number" && Number.isFinite(v)));
  if (!ok) {
    throw new Error(`note("${label}", ...) takes a finite number, a string or a list of numbers; got ${describeArgument(value)}`);
  }
  const chars = label.length + JSON.stringify(value).length;
  if (notes.length >= NOTES_MAX || notesChars + chars > NOTES_MAX_CHARS) {
    notesDropped += 1;
    return;
  }
  notes.push({ label: importing.length ? `${importing.map((frame) => frame.name).join(" > ")}: ${label}` : label, value });
  notesChars += chars;
}

/** @internal Hand over the notes a run made, and start the next run empty. */
export function __parcadTakeNotes(): { values: { label: string; value: number | string | number[] }[]; dropped: number } {
  const taken = { values: notes, dropped: notesDropped };
  notes = [];
  notesChars = 0;
  notesDropped = 0;
  // Called once before every run to discard what a run that threw left
  // behind; the brief is the other such leaving, and `build` consumes it.
  declaredBrief = undefined;
  importing = [];
  importCallStack = undefined;
  topLevelDeclared = false;
  declaredVariants = undefined;
  loadedFiles = new Map();
  filesRunning = [];
  fileSources = new Map();
  forgetHoles();
  return taken;
}

// ---------------------------------------------------------------------------
// One part inside another. A saved part is a template: `partParams` declares
// what it takes, and `importPart` runs it with the importer's values.
// ---------------------------------------------------------------------------

/** @internal How a runner hands over a saved part's source by name, or throws why it cannot. */
export type PartReader = (name: string) => string;

let partReader: PartReader | undefined;
let partApi: Record<string, unknown> | undefined;

/**
 * @internal Install how this runner reads saved parts, and the names it runs
 * every script with, so an imported part sees exactly what its importer does.
 */
export function __parcadReadPartsWith(reader: PartReader | undefined, api: Record<string, unknown>): void {
  partReader = reader;
  partApi = api;
}

/**
 * @internal How a runner hands over a font file's glyph table, read in Rust
 * (crates/parcad-font), or throws why it cannot. `file` is in the folder of
 * `part`, the imported part laying the text out, or of the script itself when
 * `part` is undefined.
 */
export type FontReader = (file: string, characters: string, part: string | undefined) => FontTable;

/** @internal A font as `glyphs.ts` holds the built-in one: metrics, a line per glyph, kerning classes. */
export interface FontTable {
  font: { unitsPerEm: number; capHeight: number; xHeight: number; ascender: number; descender: number; lineGap: number; name?: string };
  /** Characters asked for that the font has no glyph for. */
  missing: string;
  /** Characters whose outlines cross each other or themselves. */
  overlapping?: string;
  glyphs: string[];
  kerning: { left: string[]; right: string[]; pairs: string };
}

let fontReader: FontReader | undefined;
/** The fonts this run has read, by part and file: each with every character asked of it so far. */
const typefaces = new Map<string, Typeface>();

/** @internal Install how this runner reads a part's own fonts; forgets every font read before. */
export function __parcadReadFontsWith(reader: FontReader | undefined): void {
  fontReader = reader;
  typefaces.clear();
}

interface ImportFrame {
  name: string;
  given: Record<string, unknown>;
  declared: boolean;
  /** Which import of the session this is: two of one part are two. */
  run: number;
  /** What this part's own brief says of holes, once it has been called. */
  holes?: HoleCalibration;
  /** The same, from a first run of this import that stopped at it. */
  seededHoles?: HoleCalibration;
}

let importRuns = 0;

let importing: ImportFrame[] = [];
/** The stack at the outermost `importPart` call: what every shape made inside it reports as where it was made. */
let importCallStack: string | undefined;
let topLevelDeclared = false;
const MAX_IMPORT_DEPTH = 16;

/** The variant this run builds, as its runner asked; undefined for the part as it opens. */
let askedVariant: string | undefined;
let declaredVariants: DeclaredVariants | undefined;

/** @internal A part's variants as a runner hands them to the host, beside the graph and never in it. */
export interface DeclaredVariants {
  /** The variant the part opens as: the one that overrides nothing, or `default` when none is named so. */
  default: string;
  /** The one this run built. */
  built: string;
  /** Every variant, the default first, with the parameters that differ between them, worked out. */
  variants: { name: string; params: Record<string, unknown> }[];
  /** The bodies `sameInEvery` checks of this variant name. */
  same_in_every?: { body: string; in_place: boolean; why?: string }[];
}

/** @internal The variants the part `__parcadRunPart` ran declares; undefined for a part with none. */
export function __parcadTakeVariants(): DeclaredVariants | undefined {
  const taken = declaredVariants;
  declaredVariants = undefined;
  return taken;
}

/** A refusal about the importer's own call, which the importer reports as its line rather than the imported part's. */
class ImportRefusal extends Error {}

/** What a part returns, as `importPart` hands it back: a shape, or a multi-body part's object of bodies. */
export type ImportedPart = Shape & { [body: string]: any };

/** What `partParams` returns: each parameter's value, a derived one as what its function works out. */
export type PartParams<T> = { readonly [K in keyof T]: T[K] extends (...args: any[]) => infer R ? R : T[K] };

/**
 * The forms a part is made in: the second argument of {@link partParams}.
 *
 * - `variants` names each and what it overrides; `{}` names the part as it
 *   opens, which is called `default` when none does.
 * - `evaluate_part { variant: "all" }` builds and judges every one, and
 *   saving or exporting refuses while any of them fails.
 * - A variant answers "which one do I make": print two and you hold two
 *   different things. A lid open and a lid shut are one variant, and a
 *   `turns` check. A form whose fixes this one would not want is another
 *   part, and both `importPart` what they share.
 * - `{ sameInEvery: "cap" }` among the checks holds a body to one shape in
 *   every variant.
 *
 * @remarks
 * The set is named and short on purpose: three flags are eight points and ten
 * are a thousand, and what people make is a few of them (docs/DSL_GAPS.md,
 * "variants as data").
 */
export interface VariantRules<P = any> {
  /** Each variant's name and the parameters it overrides. */
  variants?: { [name: string]: Partial<P> };
  /** Given the worked-out parameters: a sentence naming the fix for values that make no part, anything falsy otherwise. */
  refuse?: (p: P) => string | false | 0 | null | undefined | void;
}

/**
 * Declare the values this part takes, and read them: what another part passes
 * when it imports this one, or the variant of it being built.
 *
 * - Returns `defaults` with what is passed laid over them. Call it once per
 *   part, in any of its files.
 * - `variants` names the forms the part is made in ({@link VariantRules});
 *   never a flag to edit by hand.
 * - Two that differ only by where a body stands are one, and a `turns` check.
 * - A function default is worked out from the others; for a function value
 *   write `null`.
 * - `refuse` returns a sentence for values that make no part.
 * - An importer or a variant sets only keys in `defaults`, each of its
 *   default's type; a default of `null` takes any.
 *
 * @example
 *     const p = partParams(
 *       { od: 8, bore: 3.4, height: 10, flange: (q) => q.height > 15 },
 *       {
 *         variants: { usual: {}, tall: { height: 30 }, heavy: { od: 12, bore: 5.5 } },
 *         refuse: (q) => q.od < q.bore + 2 && `a ${q.bore} bore leaves no wall in ${q.od}; make od ${q.bore + 2} or more`,
 *       },
 *     );
 *     const bore = cylinder(p.bore / 2, p.height + 1);
 *     const tube = cylinder(p.od / 2, p.height);
 *     return (p.flange ? tube.union(cylinder(p.od, 2).at(0, 0, 1 - p.height / 2)) : tube).cut(bore);
 *
 * @remarks
 * Every variant is worked out when the part declares them, so a misspelt key
 * or two variants that are one part are refused whichever variant is built.
 */
export function partParams<T extends Record<string, unknown>>(defaults: T, rules: VariantRules<NoInfer<PartParams<T>>> = {}): PartParams<T> {
  if (!isObject(defaults) || defaults instanceof Shape) {
    throw new Error(`partParams() takes this part's defaults as an object, e.g. partParams({ height: 10 }); got ${describeArgument(defaults)}`);
  }
  const frame = importing[importing.length - 1];
  if (frame ? frame.declared : topLevelDeclared) {
    throw new Error("partParams() is called once per part; put every parameter in that one call");
  }
  if (frame) frame.declared = true;
  else topLevelDeclared = true;

  const declared = readVariants(defaults, rules as VariantRules);
  if (!frame) {
    const built = askedVariant === undefined || askedVariant === "default" ? declared?.variants[0] : declared?.variants.find(({ name }) => name === askedVariant);
    if (askedVariant !== undefined && built === undefined) {
      throw new Error(declared ? noSuchVariant("this part", declared, askedVariant) : noVariants("this part", askedVariant));
    }
    if (declared && built) {
      declaredVariants = { default: declared.variants[0].name, built: built.name, variants: telling(declared.variants) };
      return Object.freeze({ ...built.params }) as PartParams<T>;
    }
    return Object.freeze(workedOut(defaults, {})) as PartParams<T>;
  }

  const call = `importPart(${JSON.stringify(frame.name)})`;
  let given = frame.given;
  // `variant` picks one, unless it is a parameter this part takes by that name.
  if ("variant" in given && !Object.hasOwn(defaults, "variant")) {
    const { variant, ...overrides } = given;
    if (!declared) throw new ImportRefusal(noVariants(frame.name, variant));
    const picked = variant === "default" ? declared.variants[0] : declared.variants.find(({ name }) => name === variant);
    if (!picked) throw new ImportRefusal(noSuchVariant(frame.name, declared, variant));
    given = { ...picked.overrides, ...overrides };
  }
  const refusal = wrongParams(defaults, frame.given === given ? given : omit(frame.given, "variant"), {
    took: (named) => `${call} was given ${named}, which ${frame.name} does not take`,
    gave: (key) => `${call} gave ${key}`,
  });
  if (refusal) throw new ImportRefusal(refusal);
  const params = workedOut(defaults, given);
  const refused = refusedBy(rules as VariantRules, params);
  if (refused) {
    const near = declared && nearest(declared, params);
    throw new ImportRefusal(`${call} asks for values ${frame.name} refuses: ${refused}${near ? `. The nearest variant it declares is ${JSON.stringify(near.name)}` : ""}`);
  }
  return Object.freeze(params) as PartParams<T>;
}

interface Variant {
  name: string;
  overrides: Record<string, unknown>;
  params: Record<string, unknown>;
}

/** The most variants a part declares: a save builds and judges every one. */
const VARIANTS_MAX = 32;
/** What a variant's name may be: it ends up in a file's name and on a command line. */
const VARIANT_NAME = /^[\p{L}\p{N}](?:[\p{L}\p{N} ._+-]{0,38}[\p{L}\p{N}+])?$/u;
const RULE_KEYS = ["variants", "refuse"];
const RULE_SYNONYMS: Record<string, string> = { variant: "variants", presets: "variants", configurations: "variants", configs: "variants", refuses: "refuse", validate: "refuse", invalid: "refuse" };

/**
 * The variants `rules` declares over `defaults`, worked out and held to each
 * other, the default first: the one that overrides nothing, or one called
 * `default` put there when none is. Undefined for a part that declares none.
 */
function readVariants(defaults: Record<string, unknown>, rules: VariantRules): { variants: Variant[] } | undefined {
  if (!isObject(rules) || rules instanceof Shape) {
    throw new Error(`partParams() takes its variants in a second object, partParams({ width: 80 }, { variants: { small: { width: 50 } } }); got ${describeArgument(rules)}`);
  }
  const unknown = unknownKeys(rules as Record<string, unknown>, RULE_KEYS, (key, value) => {
    const meant = RULE_SYNONYMS[normalize(key)];
    return meant === undefined ? undefined : spelled(meant, value);
  });
  if (unknown) throw new Error(`partParams()'s second argument ${unknown}. Its keys are ${list(RULE_KEYS)}.`);
  if (rules.refuse !== undefined && typeof rules.refuse !== "function") {
    throw new Error(`partParams() refuse is a function of the parameters that returns a sentence for values that make no part, or nothing; got ${describeArgument(rules.refuse)}`);
  }
  const plain: Variant = { name: "default", overrides: {}, params: workedOut(defaults, {}) };
  const refusedAsItOpens = refusedBy(rules, plain.params);
  if (refusedAsItOpens) throw new Error(`partParams()'s own defaults are values it refuses: ${refusedAsItOpens}`);
  if (rules.variants === undefined) return undefined;
  if (!isObject(rules.variants) || rules.variants instanceof Shape) {
    throw new Error(`partParams() variants is an object of names, each with what it overrides: variants: { small: { width: 50 } }; got ${describeArgument(rules.variants)}`);
  }
  const named = Object.entries(rules.variants);
  if (named.length === 0) return undefined;
  if (named.length > VARIANTS_MAX) {
    throw new Error(`partParams() declares ${named.length} variants; at most ${VARIANTS_MAX}, since a save builds and judges every one. Name the ones that are made, not every combination`);
  }
  const variants = named.map(([name, overrides]): Variant => {
    const who = `variant ${JSON.stringify(name)}`;
    if (!VARIANT_NAME.test(name)) {
      throw new Error(`${who}: a variant's name goes into file names, so it is letters, digits, spaces and . _ + -, up to 40, starting with a letter or digit, like "small" or "60 mm"`);
    }
    // An object lists such keys by size whatever order they are written in, and the first that overrides nothing is the default.
    if (/^\d+$/.test(name)) throw new Error(`${who}: a name that is only a number is listed by its size and not where you wrote it; say what it is, like "${name} mm"`);
    if (name.toLowerCase() === "all") throw new Error(`${who}: "all" asks for every variant, so none may be called that; name it for what it is`);
    if (!isObject(overrides) || overrides instanceof Shape) {
      throw new Error(`${who} is written as the parameters it overrides, ${name}: { width: 50 }, or {} for the part as it opens; got ${describeArgument(overrides)}`);
    }
    const wrong = wrongParams(defaults, overrides, { took: (keys) => `${who} sets ${keys}, which this part does not take`, gave: (key) => `${who} gives ${key}` });
    if (wrong) throw new Error(wrong);
    const params = workedOut(defaults, overrides);
    const refused = refusedBy(rules, params);
    if (refused) throw new Error(`${who} is values this part refuses: ${refused}`);
    return { name, overrides, params };
  });
  const asAFile = (name: string) => name.normalize("NFC").toLowerCase();
  variants.forEach((variant, i) => {
    const sameFile = variants.slice(0, i).find((other) => asAFile(other.name) === asAFile(variant.name));
    if (sameFile) {
      throw new Error(`variants ${JSON.stringify(sameFile.name)} and ${JSON.stringify(variant.name)} differ only by case, and an export is named after its variant: on macOS and Windows one would overwrite the other; rename one`);
    }
    const twin = variants.slice(0, i).find((other) => sameParams(other.params, variant.params));
    if (twin) throw new Error(`variants ${JSON.stringify(twin.name)} and ${JSON.stringify(variant.name)} give every parameter the same value, so they are one part; keep one, or change what it overrides`);
  });
  const opens = variants.findIndex((variant) => sameParams(variant.params, plain.params));
  const takesDefault = variants.findIndex(({ name }) => asAFile(name) === "default");
  if (takesDefault >= 0 && takesDefault !== opens) {
    throw new Error(`variant ${JSON.stringify(variants[takesDefault].name)}: that name is the part as it opens, with nothing overridden; give this one a name of its own`);
  }
  return { variants: opens < 0 ? [plain, ...variants] : [variants[opens], ...variants.filter((_, i) => i !== opens)] };
}

/**
 * Every parameter's value with `given` laid over `defaults`, a function
 * default called with the others, which it may read in any order.
 */
function workedOut(defaults: Record<string, unknown>, given: Record<string, unknown>): Record<string, unknown> {
  const keys = Object.keys(defaults);
  const done: Record<string, unknown> = {};
  const working: string[] = [];
  const read = (key: string): unknown => {
    if (Object.hasOwn(done, key)) return done[key];
    let value = Object.hasOwn(given, key) ? given[key] : defaults[key];
    if (!Object.hasOwn(given, key) && typeof value === "function") {
      if (working.includes(key)) {
        throw new Error(`partParams() works ${key} out from itself: ${[...working.slice(working.indexOf(key)), key].join(" reads ")}; give one of them a plain default`);
      }
      working.push(key);
      value = (value as (p: unknown) => unknown)(params);
      working.pop();
      if (value === undefined || typeof value === "function") {
        throw new Error(`partParams() works ${key} out with a function, which returned ${describeArgument(value)}; return its value. ${takesAFunction(key)}`);
      }
    }
    done[key] = value;
    return value;
  };
  const others = Object.defineProperties({}, Object.fromEntries(keys.map((key) => [key, { enumerable: true, get: () => read(key) }])));
  const params = checkedReads(others, keys, () => {
    const key = working[working.length - 1];
    return `partParams() works ${key} out from the other parameters, and its function takes them for one value; read the ones it needs, ${key}: (q) => q.${keys.find((other) => other !== key) ?? "width"}. ${takesAFunction(key)}`;
  });
  return Object.fromEntries(keys.map((key) => [key, read(key)]));
}

/** What to write where a function is the value and not how to work one out. */
const takesAFunction = (key: string) => `For a parameter that takes a function, write ${key}: null and use your own when it is null`;

/**
 * `params` as a rule reads it: a name that is no parameter throws, where
 * undefined would pass for false, and so does all of them read as one value.
 */
function checkedReads(params: object, keys: string[], asOneValue: () => string): Record<string, unknown> {
  return new Proxy(params as Record<string, unknown>, {
    get(target, key, receiver) {
      if (key === Symbol.toPrimitive) throw new Error(asOneValue());
      if (typeof key === "string" && !(key in target) && key !== "toJSON") {
        throw new Error(`partParams() has no parameter ${key}; it has ${list(keys)}`);
      }
      return Reflect.get(target, key, receiver);
    },
  });
}

/** What `refuse` says of these values, if it refuses them. */
function refusedBy(rules: VariantRules, params: Record<string, unknown>): string | undefined {
  const asOneValue = () => `partParams() refuse is given every parameter, and takes them for one value; read the ones it needs, refuse: (q) => q.${Object.keys(params)[0] ?? "width"} < 30 && "..."`;
  const said = rules.refuse?.(checkedReads({ ...params }, Object.keys(params), asOneValue));
  if (!said) return undefined;
  if (typeof said !== "string") {
    throw new Error(`partParams() refuse returns a sentence naming the fix, or nothing: refuse: (p) => p.width < 30 && "make width 30 or more"; it returned ${describeArgument(said)}`);
  }
  return said.trim().replace(/\.$/, "");
}

/** Why `given` cannot be laid over `defaults`: a key the part does not take, or a value of another type than its default. */
function wrongParams(
  defaults: Record<string, unknown>,
  given: Record<string, unknown>,
  say: { took: (named: string) => string; gave: (key: string) => string },
): string | undefined {
  const keys = Object.keys(defaults);
  const unknown = Object.keys(given).filter((key) => !keys.includes(key));
  if (unknown.length) {
    const named = unknown.map((key) => {
      const own = keys.find((k) => normalize(k) === normalize(key));
      return own === undefined ? key : `${key} (write ${spelled(own, given[key])})`;
    });
    const worked = workedOut(defaults, {});
    const takes = keys.length ? `takes ${list(keys.map((k) => `${k} (default ${describeArgument(worked[k])})`))}` : "takes no parameters";
    return `${say.took(list(named))}; it ${takes}`;
  }
  for (const [key, value] of Object.entries(given)) {
    const got = kindOf(value);
    if (typeof defaults[key] === "function" && got === "function") {
      return `${say.gave(key)} as a function; its default is one because ${key} is worked out from the other parameters, so give its value. ${takesAFunction(key)}`;
    }
    const usual = typeof defaults[key] === "function" ? workedOut(defaults, omit(given, key))[key] : defaults[key];
    const want = kindOf(usual);
    if (want === "null") continue;
    const unbounded = got === "number" && !Number.isFinite(value as number);
    if (got !== want || unbounded) {
      return (
        `${say.gave(key)} as ${describeArgument(value)}, ${unbounded ? "not a finite number" : article(got)}; ` +
        `its default is ${describeArgument(usual)}, ${article(want)}`
      );
    }
  }
  return undefined;
}

function omit(from: Record<string, unknown>, key: string): Record<string, unknown> {
  const { [key]: _, ...rest } = from;
  return rest;
}

function sameValue(a: unknown, b: unknown): boolean {
  return Object.is(a, b) || (isObject(a) || Array.isArray(a) ? !(a instanceof Shape) && JSON.stringify(a) === JSON.stringify(b) : false);
}

function sameParams(a: Record<string, unknown>, b: Record<string, unknown>): boolean {
  return Object.keys(a).every((key) => sameValue(a[key], b[key]));
}

/** Each variant with the parameters that tell it from the others: what every one of them shares is in the script. */
function telling(variants: Variant[]): DeclaredVariants["variants"] {
  const [first] = variants;
  const keys = Object.keys(first.params).filter((key) => variants.some(({ params }) => !sameValue(params[key], first.params[key])));
  const shown = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? Number(value.toPrecision(9)) : kindOf(value) === "shape" || typeof value === "function" ? describeArgument(value) : value);
  return variants.map(({ name, params }) => ({ name, params: Object.fromEntries(keys.map((key) => [key, shown(params[key])])) }));
}

/** The declared variant that differs from `params` in the fewest parameters. */
function nearest({ variants }: { variants: Variant[] }, params: Record<string, unknown>): Variant {
  const apart = (variant: Variant) => Object.keys(params).filter((key) => !sameValue(params[key], variant.params[key])).length;
  return variants.reduce((best, variant) => (apart(variant) < apart(best) ? variant : best));
}

function noVariants(who: string, asked: unknown): string {
  return `variant ${describeArgument(asked)} was asked for, and ${who} declares no variants; it declares them beside its parameters: partParams({ width: 80 }, { variants: { small: { width: 50 } } })`;
}

function noSuchVariant(who: string, { variants }: { variants: Variant[] }, asked: unknown): string {
  const names = variants.map(({ name }) => name);
  const meant = typeof asked === "string" ? names.find((name) => normalize(name) === normalize(asked)) : undefined;
  return `${who} has no variant ${describeArgument(asked)}${meant ? `; write ${JSON.stringify(meant)}` : ""}; its variants are ${list(names.map((name) => JSON.stringify(name)))}`;
}

function kindOf(value: unknown): string {
  if (value === null || value === undefined) return "null";
  if (value instanceof Shape) return "shape";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

function article(kind: string): string {
  return /^[aeiou]/.test(kind) ? `an ${kind}` : `a ${kind}`;
}

/**
 * Build another saved part inside this one, with its parameters set.
 *
 * - `name` is the part's name in the parts list, e.g. `"Fasteners/spacer"`;
 *   its saved `part.js` runs, not an unsaved edit of it.
 * - `params` overrides what that part's `partParams` declares;
 *   `{ variant: "tall" }` starts from a variant of it.
 * - Returns what that part returns: a shape, placed with `.at()`, or a multi-body part's object of bodies.
 * - Its tags come along; tag the import itself to tell two copies apart.
 * - So do the frames it names: `part.anchor("usb")` is one where the import
 *   now stands, to place against with `.in()` or `mate`; `part.anchors()`
 *   lists them, on whichever body has each.
 *
 * @example
 *     const spacer = importPart("spacer", { height: 12 });
 *     return box(40, 20, 4).union(spacer.at(0, 0, 8));
 *
 * @remarks
 * The imported part's `brief` stays its own: it is not judged here, and its
 * holes are drawn by it as when it is built alone. One printer prints the
 * assembly, so the importer's `holeFits` wins for a hole both state, and the
 * importer's `drawHolesLarger` for one neither gives a tested diameter. Its
 * notes arrive labelled with its name, and everything it makes reports the `importPart` line as where it
 * was made, so an error or a treatment hover points into the importer.
 */
export function importPart(name: string, params: Record<string, unknown> = {}): ImportedPart {
  if (typeof name !== "string" || !name.trim()) {
    throw new Error(`importPart() takes a part's name first, as the parts list writes it, e.g. importPart("Fasteners/spacer"); got ${describeArgument(name)}`);
  }
  if (!isObject(params) || params instanceof Shape) {
    throw new Error(`importPart(${JSON.stringify(name)}, ...) takes its parameters as an object, e.g. { height: 12 }; got ${describeArgument(params)}`);
  }
  if (importing.some((frame) => frame.name === name)) {
    const chain = [...importing.map((frame) => frame.name), name].join(" → ");
    throw new Error(`importPart(${JSON.stringify(name)}) would import a part into itself: ${chain}`);
  }
  if (importing.length >= MAX_IMPORT_DEPTH) {
    throw new Error(`importPart(${JSON.stringify(name)}) is ${MAX_IMPORT_DEPTH} imports deep; flatten the chain`);
  }
  if (!partReader || !partApi) {
    throw new Error("importPart() cannot read saved parts here; build the part in parcad, where they are");
  }
  const source = partReader(name);
  const api = partApi;
  const names = Object.keys(api);

  let fn: (...args: unknown[]) => unknown;
  try {
    fn = __parcadCompile(names, __parcadPartBody(__parcadFileBody(name, "part.js", source)), name, "part.js");
  } catch (e) {
    const at = e as { file?: string; line?: number };
    const where = typeof at.line === "number" ? ` at line ${at.line}${at.file && at.file !== "part.js" ? ` of ${at.file}` : ""}` : "";
    throw new Error(`${name} did not parse${where}: ${messageOf(e)}`);
  }
  const [label] = __parcadLabelledPartKeys(source);
  if (label) throw new Error(`${name}: ${label.message}`);

  const frame: ImportFrame = { name, given: params, declared: false, run: ++importRuns };
  const before = { notes: notes.length, notesChars, notesDropped, asked: holesAsked.length, primitives: roundPrimitives.length };
  const outerBrief = declaredBrief;
  const outerCallStack = importCallStack;
  importCallStack ??= new Error().stack;
  importing.push(frame);
  let result: unknown;
  const run = () => fn(...names.map((n) => api[n]));
  try {
    try {
      result = run();
    } catch (e) {
      if (!(e instanceof HolesSizedEarly) || e.frame !== frame) throw e;
      // Its brief came after holes it sizes: run the import again with it, as if the first had not been.
      notes.length = before.notes;
      ({ notesChars, notesDropped } = before);
      holesAsked.length = before.asked;
      for (const [key, index] of holesAskedAt) if (index >= before.asked) holesAskedAt.delete(key);
      for (const [key, sized] of sizings) if (sized.frames.includes(frame)) sizings.delete(key);
      roundPrimitives.length = before.primitives;
      for (const key of [...loadedFiles.keys()]) if (key.startsWith(fileKey(name, ""))) loadedFiles.delete(key);
      importing.length = importing.indexOf(frame) + 1;
      filesRunning = [];
      Object.assign(frame, { declared: false, holes: undefined, seededHoles: e.calibration });
      result = run();
    }
  } catch (e) {
    // A refusal of this call is the importer's line; deeper ones arrive here
    // already plain, as a line of this part.
    if (e instanceof ImportRefusal) throw new Error(e.message);
    if (!(e instanceof Error)) throw e;
    const at: FileFrame | undefined =
      e instanceof FileError ? (e.part === name ? { part: name, file: e.file, line: e.line } : undefined) : __parcadFrames(e.stack).find((f) => f.part === name);
    const shadowed = e instanceof ReferenceError ? __parcadShadowedBuiltins(source, names) : [];
    const why = shadowed.length ? __parcadShadowedBuiltinMessage(shadowed, e.message) : e.message;
    const where = at ? ` at line ${at.line}${at.file === "part.js" ? "" : ` of ${at.file}`}` : "";
    throw new Error(`${name} threw${where}: ${why}`);
  } finally {
    importing.pop();
    declaredBrief = outerBrief;
    importCallStack = outerCallStack;
  }

  const given = Object.keys(params);
  if (given.length && !frame.declared) {
    if (given.includes("variant")) throw new Error(`importPart(${JSON.stringify(name)}): ${noVariants(name, params.variant)}`);
    throw new Error(
      `importPart(${JSON.stringify(name)}) was given ${list(given)}, but ${name} takes no parameters: it never calls partParams(). ` +
        `Add partParams({ ${given.map((k) => `${k}: ...`).join(", ")} }) to it, or import it without them`,
    );
  }
  if (!(result instanceof Shape) && !isObject(result)) {
    throw new Error(`${name} returned ${describeArgument(result)}; importPart needs a part that returns a shape, or an object of named shapes`);
  }
  if (!(result instanceof Shape) && Object.isExtensible(result)) {
    const object = result as Record<string, unknown>;
    withBodyAnchors(name, object);
    // Its variants are its own: what must be the same in every one of them says nothing of the part importing one.
    if (Array.isArray(object.checks)) object.checks = object.checks.filter((check) => !isObject(check) || check.sameInEvery === undefined);
  }
  return result as ImportedPart;
}

/**
 * A multi-body part's object given `anchor(name)` and `anchors()`, which find
 * an anchor on whichever body has it; not enumerable, so they are never bodies.
 */
function withBodyAnchors(part: string, object: Record<string, unknown>): void {
  const bodies = () => returnedBodies(object).flatMap(({ name, value }): [string, Shape][] => (value instanceof Shape ? [[name, value]] : []));
  const holding = (anchor: string) => bodies().filter(([, body]) => Shape.anchorNamesOf(body).includes(anchor));
  const anchor = (anchorName: string, ...rest: unknown[]): Frame => {
    if (rest.length > 0) {
      throw new Error(
        `${part}'s anchor(name) reads an anchor off whichever of its bodies has it; to declare one, declare it on the body: ${part}.body.anchor(name, frame). Got .anchor(${[anchorName, ...rest].map(describeArgument).join(", ")}).`,
      );
    }
    const found = holding(anchorName);
    if (found.length === 1) return found[0][1].anchor(anchorName);
    if (found.length > 1) {
      const names = found.map(([body]) => body);
      throw new Error(`"${anchorName}" is an anchor of ${list(names)}, bodies of ${part}: read it from the one you mean, part.${names[0]}.anchor(${JSON.stringify(anchorName)}).`);
    }
    const every = bodies().flatMap(([body, shape]) => Shape.anchorNamesOf(shape).map((n) => ({ n, body })));
    if (!every.length) throw new Error(`no body of ${part} has an anchor, so none is called "${anchorName}"; ${part} declares them with body.anchor(name, frame).`);
    const where = byNearness(anchorName, [...new Set(every.map((e) => e.n))]).map((n) => `"${n}" (${list(every.filter((e) => e.n === n).map((e) => e.body))})`);
    throw new Error(`no body of ${part} has an anchor "${anchorName}"; its anchors are ${list(where)}.`);
  };
  const anchors = (): Record<string, Frame> => {
    const all: Record<string, Frame> = {};
    for (const [, body] of bodies()) {
      for (const n of Shape.anchorNamesOf(body)) {
        if (Object.prototype.hasOwnProperty.call(all, n)) continue;
        try {
          all[n] = anchor(n);
        } catch (e) {
          Object.defineProperty(all, n, { enumerable: true, get: () => { throw e; } });
        }
      }
    }
    return all;
  };
  for (const [key, value] of [["anchor", anchor], ["anchors", anchors]] as const) {
    if (!Object.prototype.hasOwnProperty.call(object, key) || (object[key] as { bodyAnchors?: true })?.bodyAnchors) {
      Object.defineProperty(object, key, { value: Object.assign(value, { bodyAnchors: true }), enumerable: false, configurable: true });
    }
  }
}

function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// ---------------------------------------------------------------------------
// A project in several files. modules.ts rewrites each file as a function
// body; these run each file once per build, in the project of the part whose
// code imports it, and say where in which file a failure is.
// ---------------------------------------------------------------------------

/** @internal How a runner reads, rewrites and compiles the files of a project. */
export interface FileHost {
  /** `file` of the project `part` names, the script's own when undefined; throws why not, naming the files there are. */
  read(part: string | undefined, file: string): string;
  /** `source` as the body it runs as (modules.ts's `readFile`), kept by its text where the runner can. */
  body(part: string | undefined, file: string, source: string, isModule: boolean): string;
  /** A function of `names` that runs `body`, named `url` in a stack. */
  compile(names: string[], body: string, url: string): (...args: unknown[]) => unknown;
}

const compileWithSourceUrl: FileHost["compile"] = (names, body, url) =>
  new Function(...names, `${body}\n//# sourceURL=${url}`) as (...args: unknown[]) => unknown;

const NO_FILES: FileHost = {
  read: (_part, file) => {
    throw new Error(`./${file} cannot be read here: build the part in parcad, where its project's files are`);
  },
  body: (_part, file) => {
    throw new Error(`${file} imports another file, which this runner cannot read: build the part in parcad`);
  },
  compile: compileWithSourceUrl,
};

let fileHost: FileHost = NO_FILES;
/** Lines a compiled file's frame counts above its own first line, measured per host; `null` until measured. */
let fileHeader: number | undefined | null = null;

/** @internal Install how this runner reads, rewrites and compiles a project's files; what is left out keeps the default. */
export function __parcadReadFilesWith(host: Partial<FileHost> | undefined): void {
  fileHost = { ...NO_FILES, ...host };
  fileHeader = null;
}

/** @internal Whether a script has a word that could be an `import` or `export`, the test before a runner rewrites it. */
export function __parcadUsesModules(source: string): boolean {
  return /(?:^|[^.\w$])(?:import|export)(?![\w$])/.test(source);
}

/** @internal The name a stack gives `file` of the project `part` (the script's own when undefined). */
export function __parcadFileUrl(part: string | undefined, file: string): string {
  return `${FILE_URL}${encodeURIComponent(part ?? "")}/${file}`;
}

/** @internal A function compiled by this runner's host, as every runner compiles a part and its files. */
export function __parcadCompile(names: string[], body: string, part: string | undefined, file: string) {
  return fileHost.compile(names, body, __parcadFileUrl(part, file));
}

/** @internal The text `file` runs as: rewritten by the host when it imports or exports, as written otherwise. */
export function __parcadFileBody(part: string | undefined, file: string, source: string): string {
  if (!__parcadUsesModules(source)) return source;
  try {
    return fileHost.body(part, file, source, false);
  } catch (e) {
    // A part whose comment says "export" is not a module: read as one, a
    // sloppy-mode construct would fail here, and the engine has its own words for it.
    if (/^\s*(?:import|export)\b/m.test(source)) throw e;
    return source;
  }
}

const FILE_URL = "parcad-file:";

/** A line of a project's file in a stack: the project (undefined for the script's own), the file, its line. */
export interface FileFrame {
  part: string | undefined;
  file: string;
  line: number;
}

/** @internal Every frame of `stack` in a file of a project, innermost first, at the line of the file itself. */
export function __parcadFrames(stack: string | undefined): FileFrame[] {
  if (!stack) return [];
  if (fileHeader === null) {
    try {
      fileHost.compile([], __parcadPartBody("throw new Error()"), __parcadFileUrl(undefined, "probe.js"))();
    } catch (e) {
      const at = /parcad-file:[^\s()]*?\/probe\.js:(\d+)/.exec(e instanceof Error ? (e.stack ?? "") : "");
      fileHeader = at ? Number(at[1]) - 1 : undefined;
    }
  }
  if (fileHeader == null) return [];
  const frames: FileFrame[] = [];
  for (const m of stack.matchAll(/parcad-file:([^/\s()]*)\/([\w./-]+?\.js):(\d+)/g)) {
    const line = Number(m[3]) - fileHeader;
    if (line >= 1) frames.push({ part: m[1] ? decodeURIComponent(m[1]) : undefined, file: m[2], line });
  }
  return frames;
}

/** What one file exported, handed back by the last line `modules.ts` writes. */
class ModuleExports {
  constructor(readonly values: Record<string, unknown>) {}
}

/** @internal The last line of a rewritten module. */
export function __parcadModuleExports(values: Record<string, unknown>): ModuleExports {
  return new ModuleExports(values);
}

/** @internal What `export * from` passes on: every export but the default. */
export function __parcadStarExports(values: Record<string, unknown>): Record<string, unknown> {
  const { default: _default, ...rest } = values;
  return rest;
}

/** A refusal at a line of a file: an import that cannot be met, or a file that does not parse. */
class FileError extends Error {
  constructor(
    message: string,
    readonly part: string | undefined,
    readonly file: string,
    readonly line: number,
  ) {
    super(message);
  }
}

interface LoadedFile {
  exports: Record<string, unknown>;
  done: boolean;
}

/** Each file run in this build, by project and file: run once, however many files import it. */
let loadedFiles = new Map<string, LoadedFile>();
/** The files running now, outermost first, for the chain a cycle names. */
let filesRunning: string[] = [];
/** What each file read this build held, so an error can quote its line. */
let fileSources = new Map<string, string>();

const fileKey = (part: string | undefined, file: string) => `${part ?? ""}\0${file}`;

/** How many single-letter edits turn `a` into `b`. */
function editDistance(a: string, b: string): number {
  const row = Array.from({ length: b.length + 1 }, (_, k) => k);
  for (let i = 1; i <= a.length; i++) {
    let previous = row[0];
    row[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const kept = row[j];
      row[j] = Math.min(row[j] + 1, row[j - 1] + 1, previous + (a[i - 1] === b[j - 1] ? 0 : 1));
      previous = kept;
    }
  }
  return row[b.length];
}

/** The name nearest `wanted` among `names`, for a "did you mean". */
function nearestName(wanted: string, names: string[]): string | undefined {
  let best: string | undefined;
  let bestDistance = Infinity;
  for (const name of names) {
    const d = name.toLowerCase() === wanted.toLowerCase() ? 0 : editDistance(wanted, name);
    if (d < bestDistance) {
      best = name;
      bestDistance = d;
    }
  }
  return bestDistance <= Math.max(1, Math.floor(wanted.length / 3)) ? best : undefined;
}

/**
 * @internal What a rewritten `import` line calls: `file` of the importing
 * part's project, run the first time it is asked for, and the names `from`
 * takes from it checked before any of them is used.
 */
export function __parcadImport(from: string, file: string, names: string[] | null, line: number): Record<string, unknown> {
  const part = importing[importing.length - 1]?.name;
  const key = fileKey(part, file);
  let loaded = loadedFiles.get(key);
  if (loaded && !loaded.done) {
    const chain = [...filesRunning.slice(filesRunning.indexOf(key)), key].map((k) => k.split("\0")[1]);
    throw new FileError(
      `${from} and ${file} import each other (${chain.join(" → ")}). The files of a project form layers, each importing only ` +
        `files below it: move what both need into a file neither imports, such as lib.js`,
      part,
      from,
      line,
    );
  }
  if (!loaded) {
    let source: string;
    try {
      source = fileHost.read(part, file);
    } catch (e) {
      throw new FileError(`import "./${file}": ${messageOf(e)}`, part, from, line);
    }
    fileSources.set(key, source);
    let body: string;
    try {
      body = fileHost.body(part, file, source, true);
    } catch (e) {
      const at = e as { file?: string; line?: number };
      if (typeof at.line === "number") throw new FileError(messageOf(e), part, at.file ?? file, at.line);
      throw e;
    }
    const api = partApi;
    if (!api) throw new FileError(`import "./${file}": this runner cannot run another file`, part, from, line);
    const apiNames = Object.keys(api);
    const fn = fileHost.compile(apiNames, __parcadPartBody(body), __parcadFileUrl(part, file));
    loaded = { exports: {}, done: false };
    loadedFiles.set(key, loaded);
    filesRunning.push(key);
    let result: unknown;
    try {
      result = fn(...apiNames.map((n) => api[n]));
    } catch (e) {
      loadedFiles.delete(key);
      // The import runs on its file's first line, where the bindings are hoisted;
      // the line that names it is where it was called from. Outer imports overwrite inner.
      if (typeof e === "object" && e !== null) (e as { importedFrom?: FileFrame }).importedFrom = { part, file: from, line };
      throw e;
    } finally {
      filesRunning.pop();
    }
    if (!(result instanceof ModuleExports)) {
      loadedFiles.delete(key);
      throw new FileError(`${file} returned before handing over its exports; a module ends with its declarations, not a return`, part, file, 1);
    }
    loaded.exports = result.values;
    loaded.done = true;
  }
  for (const name of names ?? []) {
    if (Object.prototype.hasOwnProperty.call(loaded.exports, name)) continue;
    const exported = Object.keys(loaded.exports);
    const near = nearestName(name, exported);
    const shown = exported.slice(0, 12).join(", ") + (exported.length > 12 ? `, and ${exported.length - 12} more` : "");
    throw new FileError(
      `./${file} has no export ${name === "default" ? "default (export default …)" : name}` +
        `${near ? `; did you mean ${near}?` : ""} ${exported.length ? `It exports ${shown}` : "It exports nothing: write export before what it shares"}`,
      part,
      from,
      line,
    );
  }
  return loaded.exports;
}

/** @internal An error's place in the script's own project: the file and line, and the line of part.js that led there. */
export interface Failure {
  message: string;
  /** Absent for part.js. */
  file?: string;
  line?: number;
}

/**
 * @internal How every runner words a failure of the script: `what` failed at
 * a line of part.js, as it always has, or at a line of another file of the
 * project with the line of part.js that called into it.
 */
export function __parcadFailure(what: string, error: unknown, entry: string): Failure {
  const located = (typeof error === "object" && error !== null ? error : {}) as { message?: unknown; stack?: string; part?: string; file?: string; line?: number };
  const message = typeof located.message === "string" ? located.message : String(error);
  let at: FileFrame | undefined;
  let calledFrom: FileFrame | undefined;
  if (error instanceof FileError || (typeof located.line === "number" && typeof located.file === "string")) {
    if (located.part === undefined) at = { part: undefined, file: located.file!, line: located.line! };
  } else {
    const frames = __parcadFrames(located.stack).filter((f) => f.part === undefined);
    at = frames[0];
    const imported = (error as { importedFrom?: FileFrame }).importedFrom;
    if (at && at.file !== ENTRY_FILE) {
      calledFrom = imported?.file === ENTRY_FILE && imported.part === undefined ? imported : [...frames].reverse().find((f) => f.file === ENTRY_FILE);
    }
  }
  if (!at) return { message: `${what}:\n${message}` };
  const source = at.file === ENTRY_FILE ? entry : fileSources.get(fileKey(undefined, at.file));
  const text = source?.split("\n")[at.line - 1];
  const where = at.file === ENTRY_FILE ? `at line ${at.line}` : `at line ${at.line} of ${at.file}`;
  const quoted = text === undefined ? "" : `\n  ${at.line} | ${text.trim()}`;
  const caller = calledFrom ? `\n  called from line ${calledFrom.line} of ${ENTRY_FILE}` : "";
  return { message: `${what} ${where}:\n${message}${quoted}${caller}`, file: at.file === ENTRY_FILE ? undefined : at.file, line: at.line };
}

/** The file a project is entered by. */
const ENTRY_FILE = "part.js";

/**
 * @internal A part's source as the body `new Function` runs it in: inside a block of its
 * own, so a part's `const clearance` shadows parcad's `clearance` instead of failing to
 * parse. The block opens on a line of its own, which puts the part one line lower.
 */
export function __parcadPartBody(source: string): string {
  return `{\n${source}\n}`;
}

/** @internal Which of parcad's names a script declares with const, let or class, found by compiling it with each as a parameter. */
export function __parcadShadowedBuiltins(source: string, names: string[]): string[] {
  if (compiles(source, names) || !compiles(source)) return [];
  // Add the names back one at a time; each one that breaks the compile is a
  // name the script declares.
  const kept: string[] = [];
  const shadowed: string[] = [];
  for (const name of names) {
    if (compiles(source, [...kept, name])) kept.push(name);
    else shadowed.push(name);
  }
  return shadowed;
}

function compiles(body: string, parameters: string[] = []): boolean {
  try {
    new Function(...parameters, body);
    return true;
  } catch {
    return false;
  }
}

/**
 * @internal What a ReferenceError means when the script declares one of parcad's names: the
 * declaration hides parcad's for the whole script, above it too, so `const clearance =
 * clearance("M5")` reads its own uninitialised self. The engines say nothing of why, and QuickJS gives no line.
 */
export function __parcadShadowedBuiltinMessage(shadowed: string[], message: string): string {
  const quoted = shadowed.map((name) => `\`${name}\``);
  const list = quoted.length === 1 ? quoted[0] : `${quoted.slice(0, -1).join(", ")} and ${quoted[quoted.length - 1]}`;
  const example = shadowed[0];
  return (
    `${message}. This script declares its own ${list}, which hides parcad's for the whole script, ` +
    `above the declaration too, so a line that means parcad's \`${example}\` reads the script's before it is set. ` +
    `Give the script's another name — \`${example}Mm\`, or one saying what it holds.`
  );
}

/** The keys of a returned object that are not bodies ({@link Part}); written as a statement, each is a label that does nothing. */
const PART_KEYS = ["checks", "mechanism"];

/** @internal A `checks:` the script wrote as a statement of its own, and the refusal naming the fix. */
export interface PartKeyLabel {
  from: number;
  to: number;
  message: string;
}

/**
 * @internal Every `checks:` written as a statement of the script's own, which
 * JavaScript reads as a label and runs as nothing. Proved by the engine, never
 * read off the text: a label may not repeat inside a statement it labels, so
 * the script wrapped in a block labelled `checks` compiles unless it has one of
 * its own; renaming every other `checks` says which. A script that does not
 * compile reports its own fault instead.
 */
export function __parcadLabelledPartKeys(source: string): PartKeyLabel[] {
  if (!compiles(source)) return [];
  const found: PartKeyLabel[] = [];
  for (const key of PART_KEYS) {
    const labelled = (body: string) => compiles(`${key}: {${body}\n}`);
    if (labelled(source)) continue;
    const occurrences = Array.from(source.matchAll(new RegExp(`\\b${key}\\b`, "g")), (m) => m.index);
    const allBut = (kept: number) =>
      occurrences.reduce((body, at) => (at === kept ? body : body.slice(0, at) + "_".repeat(key.length) + body.slice(at + key.length)), source);
    for (const at of occurrences) {
      if (labelled(allBut(at))) continue;
      const line = source.slice(0, at).split("\n").length;
      found.push({
        from: at,
        to: at + key.length,
        message:
          `\`${key}:\` at line ${line} is a JavaScript label, so the list after it is built and thrown away and the part has no ${key}. ` +
          `Put it in the returned object: return { part, ${key}: [...] }`,
      });
    }
  }
  return found;
}

function treatmentSource(method: SourceLocation["method"]): SourceLocation | undefined {
  if (importing.length) return undefined;
  if (activeTreatmentSource?.method === method) return activeTreatmentSource;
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
  "translate", "rotate", "mirror", "scale", "union", "intersection", "difference", "fillet", "chamfer",
  "shell", "trim", "bridge_holes", "teardrop_holes",
];

/** The script's word for a graph op that makes a new shape from others and so carries no anchors. */
const DROPPING_OPS: Record<string, string> = {
  split_at: "splitAt",
  piece: "pieces",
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
export class Frame {
  /** @internal */
  constructor(
    readonly origin: [number, number, number],
    readonly x: [number, number, number],
    readonly y: [number, number, number],
    readonly z: [number, number, number],
    private readonly outline?: Outline,
  ) {}

  /** Moved `x` and `y` along the frame's own x and y, and `z` out along its z. */
  at(x: number, y: number, z = 0): Frame {
    if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
      throw new Error(`a frame's at takes three distances in mm along its own x, y and z: .at(0, 15) or .at(0, 0, 2). Got .at(${[x, y, z].map(describeArgument).join(", ")}).`);
    }
    const o = add3(add3(add3(this.origin, times3(this.x, x)), times3(this.y, y)), times3(this.z, z));
    return new Frame(o, this.x, this.y, this.z, this.outline);
  }

  /**
   * Slid along its own x or y to the edge of the face it came from, staying
   * in line with where it was: `top.edge("+y")` is the middle of the top's
   * back edge, `top.at(10, 0).edge("+y")` the point 10 mm right of it, and
   * `top.edge("+y").edge("-x")` its back left corner.
   */
  edge(side: FrameAxis): Frame {
    const d = frameAxis(side, this);
    if (!d) throw new Error(`edge takes one of the frame's own sides: "+x", "-x", "+y" or "-y". Got .edge(${describeArgument(side)}).`);
    if (!this.outline) {
      throw new Error(
        `edge slides along the face a frame came from, and this frame has none to slide on: it was tilted, made by frame() or shape.frame(), read from an anchor, or comes from a curved outline's extrude. ` +
          `Take the edge first and tilt after: face("+z").edge("+y").tilt(25, "+y").`,
      );
    }
    return new Frame(add3(this.origin, times3(d, outlineReach(this.outline, this.origin, d))), this.x, this.y, this.z, this.outline);
  }

  /**
   * Turned about the line through its origin that lies in its plane, so its
   * z leans `degrees` toward its own `toward`; a wall built up from
   * `top.tilt(25, "+y")` leans 25° toward +y, hinged on that line.
   */
  tilt(degrees: number, toward: FrameAxis): Frame {
    const d = frameAxis(toward, this);
    if (!Number.isFinite(degrees) || !d) {
      throw new Error(`tilt takes an angle in degrees and the side its z leans toward: .tilt(25, "+y"). Got .tilt(${[degrees, toward].map(describeArgument).join(", ")}).`);
    }
    const c = Math.cos(degrees * DEG);
    const s = Math.sin(degrees * DEG);
    const z = add3(times3(this.z, c), times3(d, s));
    const leaned = sub3(times3(d, c), times3(this.z, s));
    const alongX = toward === "+x" || toward === "-x";
    const sign = toward[0] === "+" ? 1 : -1;
    return alongX
      ? new Frame(this.origin, times3(leaned, sign), this.y, z)
      : new Frame(this.origin, this.x, times3(leaned, sign), z);
  }

  /** Turned about its own z by `degrees`, anticlockwise seen from outside the face. */
  turn(degrees: number): Frame {
    if (!Number.isFinite(degrees)) throw new Error(`turn takes one angle in degrees, anticlockwise about the frame's z: .turn(30). Got .turn(${describeArgument(degrees)}).`);
    const c = Math.cos(degrees * DEG);
    const s = Math.sin(degrees * DEG);
    return new Frame(this.origin, add3(times3(this.x, c), times3(this.y, s)), sub3(times3(this.y, c), times3(this.x, s)), this.z, this.outline);
  }

  /** Turned over about its x: z reversed, so a shape built up from it goes into the face. */
  flip(): Frame {
    return new Frame(this.origin, this.x, times3(this.y, -1), times3(this.z, -1), this.outline);
  }

  /**
   * Slid in its own plane to over the world point `[x, y, z]`: the point
   * dropped onto the plane along the frame's own z. World coordinates from a
   * drawing or a datasheet, on a face whose own x and y run another way.
   */
  over(point: [number, number, number]): Frame {
    if (!(Array.isArray(point) && point.length === 3 && point.every((n) => typeof n === "number" && Number.isFinite(n)))) {
      throw new Error(`over takes a world point [x, y, z]: face.over([12, -30, 5]). Got .over(${describeArgument(point)}).`);
    }
    const above = dot3(sub3(point, this.origin), this.z);
    return new Frame(sub3(point, times3(this.z, above)), this.x, this.y, this.z, this.outline);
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
    return faceFrame(this.origin, z);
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
    const local = (p: V3): V3 => {
      const d = sub3(p, this.origin);
      return [dot3(d, this.x), dot3(d, this.y), dot3(d, this.z)];
    };
    const turned = (v: V3): V3 => [dot3(v, this.x), dot3(v, this.y), dot3(v, this.z)];
    if (rest.length === 0 && target instanceof Frame) {
      return { local: true, origin: local(target.origin), x: turned(target.x), y: turned(target.y), z: turned(target.z) };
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
    const world = (p: V3): V3 => add3(this.origin, alongAxes(this, p));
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
    const line = axis === "x" ? this.x : axis === "y" ? this.y : axis === "z" ? this.z : undefined;
    if (!line) {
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
    const lines: [FrameLine, V3][] = [["x", this.x], ["y", this.y], ["z", this.z]];
    const best = lines.reduce((a, b) => (Math.abs(b[1][k]) > Math.abs(a[1][k]) ? b : a))[0];
    const instead = `Its ${best} does: .reach("${best}", { ${coordinate}: ${value} }).`;
    if (Math.abs(line[k]) < 1e-9) {
      throw new Error(`the frame's ${axis} never changes world ${coordinate}: it lies square to it, so no slide along it reaches ${coordinate} = ${value}. ${instead}`);
    }
    const distance = (value - this.origin[k]) / line[k];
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

/**
 * A solid, or a step on the way to one. Every method returns a new shape, so a
 * shape can be placed twice or kept as a tool, except `tag` and `material`,
 * which change this one.
 *
 * @remarks
 * A name belongs to the node: a named copy would be a second node built twice.
 */
export class Shape {
  /** @internal Where the script made this shape: the call stack, as the engine prints it. */
  readonly createdAt = importCallStack ?? new Error().stack;

  /** Where this shape's own coordinates have gone, and the flat faces and hull it was made with. */
  private site: Site = WORLD_SITE;

  /** @internal */
  constructor(
    private readonly emit: Emit,
    private readonly kids: Shape[],
    private name?: string,
    private readonly treatment?: TreatmentCall,
    private readonly expectable?: Expectable,
  ) {
    // A fillet or chamfer leaves every flat face on its plane, so its faces stay readable; its size does not.
    if (treatment && kids[0]) this.site = { ...kids[0].site, hull: undefined };
  }

  /** @internal A primitive's flat faces and hull, in its own coordinates, for `face()` and `in()`'s anchor. */
  static withFaces(shape: Shape, made: string, faces: LocalFace[], hull?: HullPart[]): Shape {
    shape.site = { ...WORLD_SITE, faces, hull, made };
    return shape;
  }

  /** @internal A union's hull: every part's, where they now stand; none if a part's is unknown. Its anchors are every part's. */
  static joined(shape: Shape, parts: Shape[]): Shape {
    const hulls = parts.map((part) => part.site.hull && part.site.hull.map((piece) => moveHull(piece, part.site.m, part.site.t)));
    shape.site = { ...WORLD_SITE, hull: hulls.every((h) => h) ? hulls.flat() as HullPart[] : undefined, made: "union" };
    return Shape.mergingAnchors(shape, parts);
  }

  /** @internal Every anchor of `parts`, merged by name onto `shape`, whose own coordinates are the world's. */
  static mergingAnchors(shape: Shape, parts: Shape[]): Shape {
    const anchors = mergedAnchors(parts.map((part) => anchorsInWorld(part.site)));
    if (anchors) shape.site = { ...shape.site, anchors };
    return shape;
  }

  /** @internal `base`'s anchors carried onto `shape`, an op on it that leaves every position where it was. */
  static keepingAnchors(shape: Shape, base: Shape): Shape {
    return Shape.mergingAnchors(shape, [base]);
  }

  /** `from`'s node moved on by world = m · p + t, its faces carried along. Static, so a script never sees it on a shape. */
  private static moved(from: Shape, emit: Emit, m: M3, t: V3): Shape {
    const shape = new Shape(emit, [from]);
    shape.site = moveSite(from.site, m, t);
    return shape;
  }

  /** @internal Source call that authored this selected-edge treatment. */
  get treatmentCall(): TreatmentCall | undefined {
    return this.treatment;
  }

  /**
   * Name this shape's faces, for selectors (`on`, `between`) and for
   * `tag_extents` in the report. Changes this shape in place and returns it;
   * a second tag replaces the first everywhere the shape is used.
   *
   * @remarks
   * Tags are the only stable way to point at part of a model: they name the
   * step that made a surface, not its position in a list, so they survive any
   * change of dimensions or ordering.
   */
  tag(name: string): Shape {
    this.name = name;
    return this;
  }

  /**
   * Mark this body as a reference: a real object the part is checked
   * against — a stack of coins, a tipped coin at a mouth — that is not the
   * part. Mark the shape the returned object names; it changes the shape in
   * place.
   *
   * - Built, drawn in blue, measured alone (`named_bodies`, `reference:
   *   true`) and against every body (`between_bodies`), so a `clear` or
   *   `interferes` check can name it.
   * - Never exported, probed, or counted: not in `bodies`, `volume_mm3`,
   *   `size` or `stands_on`.
   * - It may cut its own room in another body, `holder.cut(stack.offset(0.2))`;
   *   built into one any other way, it is refused.
   * - At least one body must not be a reference.
   *
   * @example
   *     const plate = box(60, 40, 3).at(0, 0, 1.5).tag("plate");
   *     const stack = cylinder(12, 20).at(0, 0, 13.5).reference();
   *     return { plate, stack, checks: [{ clear: ["plate", "stack"], atLeast: 0.2 }] };
   *
   * @remarks
   * A method on the shape rather than a `reference: [...]` list on the
   * returned object: the object then stays names-to-shapes with one data
   * key (`checks`); a name in a list can be misspelt and refer to nothing;
   * and the mark travels with the shape the way `.tag()` and `.material()`
   * do, read off the body the object names. Like a tag it changes the shape
   * in place, so every use of that shape carries it: a cut, which only takes
   * material away, may use it, and anything that would add its material to
   * the part is refused.
   */
  reference(): Shape {
    this.isReference = true;
    return this;
  }

  private isReference = false;

  /** @internal */
  get referenceBody(): boolean {
    return this.isReference;
  }

  /**
   * Which way a body drawn in its assembled position prints, when printed on
   * its own: the axis that points up on the printer. Mark the shape the
   * returned object names, like `.reference()`.
   *
   * - `"+z"` is as drawn, the default; `"-z"` prints it upside down; `"x"`,
   *   `"-x"`, `"y"`, `"-y"` stand it on a side; `[x, y, z]` is any direction.
   * - `print_check` measures overhang and bed contact this way up; the
   *   export is as drawn.
   * - Bodies printed together — a print-in-place hinge, a drawer in its
   *   frame — share one orientation and take none of this: draw them as they
   *   print and let a `turns` or `slides` check move them ({@link TurnCheck}).
   * - A reference body has none.
   *
   * @example
   *     // a pin drawn lying in its bracket, printed standing on its end
   *     const bracket = box(30, 12, 12).at(0, 0, 6).cut(cylinder(2.1, 14).rotate("y", 90).at(0, 0, 8));
   *     const pin = cylinder(2, 36).rotate("y", 90).at(0, 0, 8).printedUp("x");
   *     return { bracket, pin };
   */
  printedUp(up: PrintAxis | [number, number, number]): Shape {
    this.printUp = Shape.upOnThePrinter("printedUp", up);
    return this;
  }

  private static upOnThePrinter(who: string, up: PrintAxis | [number, number, number]): [number, number, number] {
    const axes: Record<PrintAxis, [number, number, number]> = {
      "+x": [1, 0, 0], x: [1, 0, 0], "-x": [-1, 0, 0],
      "+y": [0, 1, 0], y: [0, 1, 0], "-y": [0, -1, 0],
      "+z": [0, 0, 1], z: [0, 0, 1], "-z": [0, 0, -1],
    };
    if (typeof up === "string" && up in axes) return axes[up];
    if (Array.isArray(up) && up.length === 3 && up.every((n) => typeof n === "number" && Number.isFinite(n))) {
      const len = Math.hypot(up[0], up[1], up[2]);
      if (len === 0) throw new Error(`${who} takes a direction with some length; [0, 0, 0] points nowhere`);
      return [up[0] / len, up[1] / len, up[2] / len];
    }
    throw new Error(
      `${who} takes the axis that points up on the printer — "+z" (as drawn), "-z", "x", "-x", "y", "-y" — or a direction [x, y, z]; got ${describeArgument(up)}`,
    );
  }

  private printUp?: [number, number, number];

  /** @internal */
  get printedUpDirection(): [number, number, number] | undefined {
    return this.printUp;
  }

  /**
   * Say this body is made another way than printing: cut from a
   * {@link sheet}. The print check then holds it to that process instead of
   * to a printer. Mark the shape the returned object names, like
   * `.reference()`; it changes the shape in place.
   *
   * - A body is one of: printed (the default), made, bought
   *   ({@link Shape.bought}), or a reference.
   * - A sheet body is one piece of the sheet; give each piece its own body.
   * - It may cut its own slot in another body, `frame.cut(shelf)`; built into
   *   one any other way, it is refused.
   *
   * @example
   *     const ply = sheet(18, { material: "birch plywood" });
   *     const shelf = box(600, 250, 18).at(0, 0, 9).made(ply);
   *     const bracket = box(40, 30, 4).at(0, -100, -2);
   *     return { shelf, bracket };
   */
  made(process: Process): Shape {
    if (!isObject(process) || process.kind !== "sheet") {
      throw new Error(`made() takes a process, which so far is a sheet: .made(sheet(18)); got ${describeArgument(process)}`);
    }
    this.process = { ...process };
    return this;
  }

  private process?: Process;

  /** @internal */
  get madeProcess(): Process | undefined {
    return this.process;
  }

  /**
   * Say this body is bought, not made — a bearing, a magnet, an LED strip —
   * so its shape stands in for the real part and the print check leaves it
   * out. Mark the shape the returned object names; it changes the shape in
   * place.
   *
   * - `name` is what to buy, in your own words; the reply echoes it.
   * - It is measured and in `between_bodies` like any body, so a check can
   *   hold its fit: `{ clear: ["magnet", "holder"], atLeast: 0.1 }`.
   * - It may cut its own seat in another body, `holder.cut(magnet.offset(0.1))`;
   *   built into one any other way, it is refused.
   *
   * @example
   *     const holder = cylinder(8, 6).at(0, 0, 3).cut(cylinder(5.1, 3.2).at(0, 0, 4.5));
   *     const magnet = cylinder(5, 3).at(0, 0, 4.5).bought("10 x 3 mm neodymium magnet");
   *     return { holder, magnet };
   */
  bought(name: string): Shape {
    if (typeof name !== "string" || !name.trim()) {
      throw new Error(`bought() takes what is bought, in your own words: .bought("608 bearing"); got ${describeArgument(name)}`);
    }
    this.purchase = name;
    return this;
  }

  private purchase?: string;

  /** @internal */
  get boughtName(): string | undefined {
    return this.purchase;
  }

  /**
   * How this body looks in the window, and the colour a 3MF gives it for a
   * printer with several filaments. Nothing measured reads it, and an agent's
   * render shows it only with `materials: true`. Changes this shape in place
   * and returns it.
   *
   * - One material per solid: a body wears the outermost one in it, a union
   *   the first operand's, a cutter's never. Two colours are two bodies.
   *
   * @example return { base: box(40, 40, 10).material({ color: "#8a9099", metalness: 0.9 }), lid: box(40, 40, 2).at(0, 0, 7) }
   */
  material(material: Material): Shape {
    const { roughness = 0.5, metalness = 0, opacity = 1, clearcoat = 0 } = material;
    for (const [name, value] of [["roughness", roughness], ["metalness", metalness], ["clearcoat", clearcoat]] as const) {
      if (!(value >= 0 && value <= 1)) {
        throw new Error(`material ${name} ${value} is outside 0 to 1`);
      }
    }
    if (!(opacity > 0 && opacity <= 1)) {
      throw new Error(`material opacity ${opacity} must be above 0 and at most 1`);
    }
    const color = fullHex("colour", material.color);
    const emissive = material.emissive === undefined ? undefined : fullHex("emissive", material.emissive);
    this.look = { color, roughness, metalness, opacity, clearcoat, ...(emissive && { emissive }) };
    return this;
  }

  private look?: Material;

  /** @internal */
  get materialSpec(): Material | undefined {
    return this.look;
  }

  /** @internal */
  get tagName(): string | undefined {
    return this.name;
  }

  /** Which of the run's cylinders and cones this is, in the order they were drawn. */
  private round?: number;

  /** @internal Number a cylinder or cone; static, so a script never sees it on a shape. */
  static roundAs(shape: Shape, index: number): Shape {
    shape.round = index;
    return shape;
  }

  /** @internal */
  get roundIndex(): number | undefined {
    return this.round;
  }

  /** What `tag`, `reference`, `printedUp`, `made`, `bought`, `material` and `anchor` set in place, carried to a shape that replaces this one. */
  private static carryMarks(from: Shape, to: Shape): Shape {
    to.name = from.name;
    to.isReference = from.isReference;
    to.printUp = from.printUp;
    to.process = from.process;
    to.purchase = from.purchase;
    to.look = from.look;
    to.declared = new Set(from.declared);
    to.site = { ...to.site, anchors: anchorsOwnTo(to.site, anchorsInWorld(from.site)) };
    return to;
  }

  /** @internal Shapes this one is built from. */
  get children(): readonly Shape[] {
    return this.kids;
  }

  /** Children from this index on are cutters: they only take material away. */
  private firstCutter = Number.POSITIVE_INFINITY;

  private static cutting(shape: Shape): Shape {
    shape.firstCutter = 1;
    return shape;
  }

  /** @internal The children whose material can end up in this shape: all but a cut's or a trim's tools. */
  get materialChildren(): readonly Shape[] {
    return this.kids.slice(0, this.firstCutter);
  }

  /** @internal Produce the JSON node, given ids already assigned to children. */
  toNode(childIds: number[]): Record<string, unknown> {
    return this.emit(childIds);
  }

  /** Move by `x`, `y`, `z` millimetres from where the shape currently sits. */
  translate(x: number, y: number, z = 0): Shape {
    if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
      const given = [x, y, z].map(describeArgument).join(", ");
      throw new Error(
        `translate takes three finite distances in mm: .at(x, y, z). Got .at(${given}); an array of ` +
          `coordinates is the OpenSCAD form, and NaN is usually arithmetic on a name that is undefined.`,
      );
    }
    return Shape.moved(this, ([child]) => ({ op: "translate", child, by: { x, y, z } }), WORLD_SITE.m, [x, y, z]);
  }

  /**
   * Alias for {@link translate} that reads better when placing a feature.
   * On another shape's face, slanted or not, place it in that face's frame
   * instead of working out where it lands: `.in(slope.face("+z"), "bottom")`.
   * A world height on a tilted frame is `frame.reach`, a world point in it `frame.toLocal`.
   */
  at(x: number, y: number, z = 0): Shape {
    return this.translate(x, y, z);
  }

  /**
   * Rotate about an axis through the origin, in degrees. Positive turns
   * anticlockwise seen from the axis's + end: `.rotate("z", 90)` takes +X to
   * +Y, and `.rotate("x", 90)` takes +Z to -Y, so a Z cylinder lies along Y.
   * `{ at: [x, y, z] }` turns about the parallel axis through that point
   * instead: a lid about its hinge, `.rotate("x", 110, { at: [0, 30, 20] })`.
   * To lean a shape on another's face, tilt that face's frame and place it
   * in it, with no sin or cos: `.in(base.face("+z").tilt(25, "+y"), "bottom")`;
   * a world point in a tilted frame is `frame.toLocal([x, y, z])`, and where
   * it meets a world height `frame.reach("y", { z: 40 })`.
   */
  rotate(axis: Vec3 | "x" | "y" | "z" | [number, number, number], degrees: number, options?: { at?: [number, number, number] }): Shape {
    const a = axisVector(axis);
    // `arguments`, not a rest parameter: the signature is what read_docs
    // shows, and a rest parameter would read as more arguments accepted.
    const givenAll = Array.from(arguments as ArrayLike<unknown>);
    const pivot = (options as { at?: unknown } | undefined)?.at;
    const pivotOk =
      options === undefined ||
      (isObject(options) && Object.keys(options).every((k) => k === "at") && Array.isArray(pivot) && pivot.length === 3 && pivot.every((n) => typeof n === "number" && Number.isFinite(n)));
    if (givenAll.length > 3 || !a || !Number.isFinite(degrees) || !pivotOk) {
      const given = givenAll.map(describeArgument).join(", ");
      const openscad =
        typeof options === "number" || typeof axis === "number"
          ? " Three angles is the OpenSCAD form; here it is three calls: .rotate(\"x\", a).rotate(\"y\", b).rotate(\"z\", c)."
          : "";
      throw new Error(
        `rotate takes one axis and one angle in degrees: .rotate("z", 45), .rotate({ x: 0, y: 1, z: 1 }, 30) ` +
          `for a diagonal axis, or .rotate("x", 110, { at: [0, 30, 20] }) about an axis through a point. Got .rotate(${given}).${openscad}`,
      );
    }
    if (pivot) {
      const [px, py, pz] = pivot as [number, number, number];
      return this.translate(-px, -py, -pz).rotate(axis, degrees).translate(px, py, pz);
    }
    return Shape.moved(this, ([child]) => ({ op: "rotate", child, axis: a, degrees }), rotationMatrix([a.x, a.y, a.z], degrees), [0, 0, 0]);
  }

  /**
   * Reflect in the plane through the origin whose normal is `axis`:
   * `.mirror("x")` flips X, across the YZ plane.
   *
   * - A symmetric part is `union(half, half.mirror("x"))`.
   * - Mirror only a half. A body spanning the plane refills a hole cut on one
   *   side from its own uncut reflection; mirror the features, or cut after
   *   the union.
   *
   * @remarks
   * The refilled hole was measured: the part still builds and nothing warns.
   * A reflection is an isometry, so no surface changes type.
   */
  mirror(axis: Vec3 | "x" | "y" | "z"): Shape {
    const normal = axisVector(axis);
    const givenAll = Array.from(arguments as ArrayLike<unknown>);
    if (givenAll.length > 1 || !normal) {
      const given = givenAll.map(describeArgument).join(", ");
      throw new Error(
        `mirror takes the normal of the plane to reflect in: .mirror("x") flips X across the YZ plane, ` +
          `or .mirror({ x: 1, y: 1, z: 0 }) for a diagonal plane. Got .mirror(${given}).` +
          (givenAll.length > 1 || typeof axis === "number"
            ? " A vector of flags is the OpenSCAD form; here it is one axis name, or one normal."
            : ""),
      );
    }
    return Shape.moved(this, ([child]) => ({ op: "mirror", child, normal }), reflectionMatrix([normal.x, normal.y, normal.z]), [0, 0, 0]);
  }

  /**
   * Resize about the origin: one factor uniformly, three per axis.
   * `sphere(10).scale(2, 1, 0.5)` is an ellipsoid with semi-axes 20, 10, 5.
   *
   * - Factors must be positive; a reflection is `mirror`.
   * - Stretching turns circles into ellipses, which `curve: "circle"` no
   *   longer finds. Fillet after stretching.
   */
  scale(x: number, y = x, z = x): Shape {
    // Only the form is checked here; a negative factor reaches the kernel,
    // whose refusal names mirror() and is what eval/cases measures.
    if (![x, y, z].every((factor) => Number.isFinite(factor) && factor !== 0)) {
      const given = [x, y, z].map(describeArgument).join(", ");
      throw new Error(
        `scale takes one factor, or three: .scale(2) doubles the part, .scale(2, 1, 0.5) stretches it ` +
          `per axis. Got .scale(${given}). An array of factors is the OpenSCAD form, and a reflection is .mirror("x").`,
      );
    }
    return Shape.moved(this, 
      ([child]) => ({ op: "scale", child, by: { x, y, z } }),
      [
        [x, 0, 0],
        [0, y, 0],
        [0, 0, z],
      ],
      [0, 0, 0],
    );
  }

  /**
   * A frame on one of this shape's flat faces, to place another shape on
   * with `in`.
   *
   * - `direction` is the way the face points now: `"+z"` or `"top"`, `"-y"`
   *   or `"front"`, `"+x"`, … or a vector; the nearest face is taken.
   * - Origin: the face's middle (an extrude's ends: its outline's 0, 0; its
   *   walls: that edge's middle, halfway up). z out, y up the face, x right
   *   seen from outside: a box's top has x +X y +Y, bottom x +X y -Y, back
   *   x -X, right x +Y, left x -Y, sides y +Z.
   * - Box, cylinder and cone ends, extrude. After a cut, fillet or chamfer it
   *   is the face as made; after a union, ask the part: `base.face("+z")`.
   *
   * @example
   *     // a post 12 across and 15 tall, standing square on a 20° slope
   *     const wedge = extrude([[-30, 0], [30, 0], [30, 31.84], [-30, 10]], 50).in(frame().facing("+x"));
   *     const post = cylinder(6, 15).in(wedge.face("+z"), "bottom");
   *     return wedge.union(post);
   */
  face(direction: FaceDirection): Frame {
    const word = typeof direction === "string" ? (FACE_WORDS[direction] ?? direction) : undefined;
    const axis = word === undefined ? undefined : axisNamed(word);
    const vector = Array.isArray(direction) && direction.length === 3 && direction.every((n) => typeof n === "number" && Number.isFinite(n)) && direction.some((n) => n !== 0)
      ? unit3(direction as V3)
      : undefined;
    const want = axis ?? vector;
    if (!want) {
      throw new Error(
        `face takes the way the face points: "+z" (or "top"), "-z", "+y", "-y" (or "front"), "+x", "-x", or a vector such as [0, -1, 1]. Got .face(${describeArgument(direction)}).`,
      );
    }
    const site = this.site;
    if (!site.faces) throw new Error(Shape.faceless(this));
    if (!site.faces.length) {
      throw new Error(`a ${site.made} has no flat face; its frame() is its centre and axes, to place a shape against it.`);
    }
    const { m, t } = site;
    const rows: M3 = [cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1])];
    const handed = Math.sign(dot3(m[0], rows[0])) || 1;
    const point = (p: V3) => add3(mulMV(m, p), t);
    const faces = site.faces.map((f) => {
      const normal = unit3(times3(mulMV(rows, f.normal), handed));
      return {
        origin: point(f.origin),
        normal,
        outline: f.outline && outlineOf(f.outline.points.map(point), f.outline.arcs.map((a) => ({ ...a, centre: point(a.centre), u: mulMV(m, a.u), v: mulMV(m, a.v) }))),
        facing: dot3(normal, want),
      };
    });
    faces.sort((a, b) => b.facing - a.facing);
    const [best, next] = faces;
    const shown = (v: V3) => `[${v.map((k) => Number(k.toFixed(3)) + 0).join(", ")}]`;
    const asked = typeof direction === "string" ? `"${direction}"` : shown(want);
    if (best.facing < 0.5) {
      throw new Error(
        `no flat face of this ${site.made} points within 60° of ${asked}; its flat faces point ${faces.map((f) => shown(f.normal)).join(", ")}. Ask for one of those, or a vector near it.`,
      );
    }
    if (next && best.facing - next.facing < 1e-9) {
      throw new Error(
        `two faces of this ${site.made} point ${asked} equally, ${shown(best.normal)} and ${shown(next.normal)}: name one by its own direction, .face(${shown(best.normal)}).`,
      );
    }
    return faceFrame(best.origin, best.normal, best.outline);
  }

  /**
   * The frame this shape was made in, where its moves since have taken it:
   * its origin and its own X, Y and Z. A cylinder's axis is `frame().z`
   * through `frame().origin`; after a mirror, y is z × x.
   *
   * @example
   *     // a hole along a tilted rod's axis, through its whole length
   *     const rod = cylinder(4, 30).rotate("x", 30).at(0, 0, 20);
   *     return rod.cut(cylinder(1, 40).in(rod.frame()));
   */
  frame(): Frame {
    const { m, t } = this.site;
    const z = unit3(column(m, 2));
    const x0 = column(m, 0);
    const x = unit3(sub3(x0, times3(z, dot3(x0, z))));
    return new Frame(t, x, cross3(z, x), z);
  }

  /**
   * This shape placed in a frame: its X, Y and Z run along the frame's x, y
   * and z, and its own origin, or the point `anchor` names, sits on the
   * frame's origin.
   *
   * - `anchor` names a point of the shape's bounding box by its sides, as
   *   the shape now stands: `"bottom"` stands it on the frame (a turned
   *   shape by its lowest point), `"bottom front"` puts its lower front edge
   *   there, `"top"` hangs it below. Unnamed axes keep the shape's own origin;
   *   `"center"` centres them on its box.
   * - Without one the shape is centred on the frame: a cutter cuts half its
   *   length deep, as a hole through a face wants.
   * - Frames come from `face`, `frame()`, `frame(x, y, z)` and `anchor(name)`.
   *
   * @example
   *     // a back leaning 25° from upright, its front on a line 20 in from the base's back edge
   *     const base = box(80, 70, 6).in(frame(), "bottom");
   *     const hinge = base.face("+z").edge("+y").at(0, -20).tilt(25, "+y");
   *     return base.union(box(80, 4, 100).in(hinge, "bottom front"));
   *
   * @remarks
   * The anchor reads the shape's size from what the script made (a box's
   * corners, a cylinder's rims, a sphere's ball), exact through moves, turns,
   * mirrors, scales and unions; after a cut or a treatment it is refused,
   * because the script no longer knows the size.
   */
  in(frame: Frame, anchor?: string): Shape {
    if (isLocalFrame(frame)) {
      throw new Error(
        `in takes a frame in world mm, and this is one frame read in another's coordinates, what toLocal returns: placed by local numbers, the shape would land somewhere else. ` +
          `Place in the frame itself (shape.in(key.frame())), or make it a frame again with the frame it was read in: shape.in(deck.toWorld(local)).`,
      );
    }
    if (!(frame instanceof Frame)) {
      throw new Error(
        `in takes a frame: shape.in(base.face("+z")), shape.in(rod.frame()) or shape.in(frame(0, 0, 10).tilt(15, "+y")). Got .in(${describeArgument(frame)}).`,
      );
    }
    const named = typeof anchor === "string" && typeof anchorSides(anchor) === "string" && Shape.anchorNamesOf(this).includes(anchor);
    if (named) {
      throw new Error(
        `in's anchor names sides of the shape's box, and "${anchor}" is a frame this shape names: to put that frame on this one, facing it, ` +
          `write shape.mate(shape.anchor(${JSON.stringify(anchor)}), frame).`,
      );
    }
    const a = anchor === undefined ? ([0, 0, 0] as V3) : Shape.anchorPoint(this, anchor);
    const [x, y, z] = sub3(frame.origin, add3(add3(times3(frame.x, a[0]), times3(frame.y, a[1])), times3(frame.z, a[2])));
    return orient(this, frame.x, frame.y, frame.z).at(x, y, z);
  }

  /**
   * Name a frame on this shape, so a part that imports it places against it
   * by name: `board.anchor("usb", face)` declares, `board.anchor("usb")` reads.
   *
   * - Declaring changes the shape in place and returns it; reading returns a
   *   `Frame` in world mm, moved by every `at`, `rotate`, `mirror`, `in` and
   *   `mate` since, and through `importPart`.
   * - z points out of the part, the way a neighbour comes from: out of a mouth.
   * - Kept by cut, fillet, shell and the like, never taken from a cutter; a
   *   union keeps every part's, and a name two parts share is refused on read.
   * - Place with `.in(board.anchor("usb"))`, or face it:
   *   `plug.mate(plug.anchor("tip"), board.anchor("usb"))`.
   *
   * @example
   *     // a board naming its USB mouth, and the wall in front of it with a port where the mouth is
   *     const pcb = box(21, 51, 1).in(frame(), "bottom");
   *     const usb = box(9, 7, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
   *     const board = union(pcb, usb).anchor("usb", usb.face("-y"));
   *     const wall = box(30, 12, 2).in(board.anchor("usb").at(0, 0, 1), "bottom");
   *     return { board, wall: wall.cut(box(11, 5, 8).in(board.anchor("usb"))) };
   *
   * @remarks
   * An anchor is the script's statement of a place, kept in the shape's own
   * coordinates, so it is exact through moves and through ops that leave
   * every position where it was; an op that makes a new shape from others
   * (`splitAt`, `pieces`, a patch) or moves its surfaces (`offset`,
   * `thicken`) carries none, and a read names it;
   * `repeat` numbers its copies' anchors. The reply measures each anchor on
   * the built part: `anchors` gives its origin, its z, `off_surface_mm`, 0 on
   * the surface, and there `z_points`, out of the body or into it. BOSL2,
   * build123d, Onshape and SolidWorks name frames on a part too; none
   * measures one.
   */
  anchor(name: string): Frame;
  anchor(name: string, frame: Frame): Shape;
  anchor(name: string, frame?: Frame, ...rest: unknown[]): Frame | Shape {
    const call = `.anchor(${[name, frame, ...rest].filter((v, i) => i === 0 || v !== undefined).map((v) => (v instanceof Frame ? "a frame" : describeArgument(v))).join(", ")})`;
    if (typeof name !== "string" || !ANCHOR_NAME.test(name)) {
      throw new Error(
        `anchor's name is a word of letters, digits, - and _, starting with a letter: board.anchor("usb", face) declares one, board.anchor("usb") reads it. Got ${call}.`,
      );
    }
    if (rest.length > 0) {
      throw new Error(`anchor takes a name and, to declare it, one frame: board.anchor("usb", usb.face("-y")). Got ${call}.`);
    }
    if (frame === undefined) return Shape.readAnchor(this, name);
    if (!(frame instanceof Frame)) {
      const given: unknown = frame;
      const why = isLocalFrame(given)
        ? `this is one frame read in another's coordinates, what toLocal returns; make it a frame again with deck.toWorld(local)`
        : given instanceof Shape
          ? `a shape's own frame is shape.frame(), a face's shape.face("+z")`
          : isPoint(given)
            ? `a point becomes a frame with frame(x, y, z), or face.at(x, y) on a face`
            : `frames come from face(), frame() and frame(x, y, z)`;
      throw new Error(`anchor declares a name for a frame in world mm: board.anchor("usb", usb.face("-y")); ${why}. Got ${call}.`);
    }
    if (this.declared.has(name)) {
      throw new Error(`this shape already declares "${name}"; a name is declared once on a shape. Give the second its own name, "${name}2". Got ${call}.`);
    }
    this.declared.add(name);
    const back = inverse3(this.site.m);
    const own = (v: V3) => mulMV(back, v);
    const declared: LocalAnchor = { origin: own(sub3(frame.origin, this.site.t)), x: own(frame.x), y: own(frame.y), z: own(frame.z) };
    this.site = { ...this.site, anchors: { ...this.site.anchors, [name]: [declared] } };
    return this;
  }

  /** Names this shape declared itself; one carried from a part it was made of may be declared again, to settle which copy is meant. */
  private declared = new Set<string>();

  /**
   * Every anchor of this shape by name, each a `Frame` where the shape stands
   * now, as `anchor(name)` reads it.
   *
   * - A name two parts of a union share is refused when its value is read.
   *
   * @example
   *     // a plate drilled at every screw a motor's face names, wherever the motor stands
   *     const motor = box(42, 42, 4).in(frame(), "bottom");
   *     grid(2, 2, 31, 31).forEach(([x, y], i) => motor.anchor(`screw${i}`, motor.face("+z").at(x, y)));
   *     const holes = Object.values(motor.at(0, 0, 10).anchors()).map((f) => cylinder(1.7, 20).in(f));
   *     return box(60, 60, 5).at(0, 0, 16.5).cut(...holes);
   */
  anchors(): Record<string, Frame> {
    const all: Record<string, Frame> = {};
    for (const name of Object.keys(this.site.anchors ?? {})) {
      try {
        all[name] = Shape.readAnchor(this, name);
      } catch (e) {
        Object.defineProperty(all, name, { enumerable: true, get: () => { throw e; } });
      }
    }
    return all;
  }

  /** @internal `copy`'s anchors renamed `name-index`, for the copies of a pattern: the dash keeps "a" and "a1" from numbering into one name. */
  static numberingAnchors(copy: Shape, index: number): Shape {
    const anchors = copy.site.anchors;
    if (anchors) copy.site = { ...copy.site, anchors: Object.fromEntries(Object.entries(anchors).map(([name, copies]) => [`${name}-${index}`, copies])) };
    return copy;
  }

  /** @internal Every copy of every anchor of `shape`, where it stands, for the kernel to measure. */
  static graphAnchors(shape: Shape, body?: string): GraphAnchor[] {
    const vec = (v: V3): Vec3 => ({ x: v[0], y: v[1], z: v[2] });
    return Object.entries(anchorsInWorld(shape.site) ?? {}).flatMap(([name, copies]) =>
      copies.map((a) => ({ name, ...(body !== undefined && { body }), origin: vec(a.origin), z: vec(unit3(a.z)) })),
    );
  }

  /** @internal The anchor names `shape` holds, for a refusal that lists them; static, so a script never sees it on a shape. */
  static anchorNamesOf(shape: Shape): string[] {
    return Object.keys(shape.site.anchors ?? {});
  }

  /** The anchor `name` of `shape` where it stands now, or the refusal naming why it cannot be read. */
  private static readAnchor(shape: Shape, name: string): Frame {
    const { m, t, anchors } = shape.site;
    const copies = anchors && Object.prototype.hasOwnProperty.call(anchors, name) ? anchors[name] : undefined;
    if (!copies) throw new Error(Shape.noAnchor(shape, name));
    const shown = (v: V3) => `[${v.map((k) => Number(k.toFixed(3)) + 0).join(", ")}]`;
    if (copies.length > 1) {
      throw new Error(
        `"${name}" is an anchor of ${copies.length} of the shapes this one is made of, at ${copies.map((c) => shown(add3(mulMV(m, c.origin), t))).join(", ")}, ` +
          `so which one is meant is not known. Read it from one of them before they are joined (post.anchor("${name}")), or declare it on each copy under a name of its own.`,
      );
    }
    const [a] = copies;
    const [x, y, z] = [a.x, a.y, a.z].map((v) => unit3(mulMV(m, v)));
    if (Math.abs(dot3(x, y)) > 1e-6 || Math.abs(dot3(y, z)) > 1e-6 || Math.abs(dot3(z, x)) > 1e-6) {
      throw new Error(
        `anchor "${name}" was stretched by a scale with unequal factors, and its axes are no longer square to each other. ` +
          `Read it before the scale, or scale by one factor: .scale(2).`,
      );
    }
    return new Frame(add3(mulMV(m, a.origin), t), x, cross3(z, x), z);
  }

  /** Why `shape` has no anchor `name`: the op that let it go, or the names it has, nearest first. */
  private static noAnchor(shape: Shape, name: string): string {
    const lost = Shape.droppedAnchor(shape, name);
    if (lost) return lost;
    const names = Shape.anchorNamesOf(shape);
    if (!names.length) {
      return `this shape has no anchors, so none is called "${name}". Declare one where the shape is made, board.anchor("${name}", usb.face("-y")), then read it.`;
    }
    return `this shape has no anchor "${name}"; its anchors are ${list(byNearness(name, names).map((n) => `"${n}"`))}.`;
  }

  /** The refusal for an anchor declared on a shape below `shape` that an op on the way did not carry, or undefined. */
  private static droppedAnchor(shape: Shape, name: string): string | undefined {
    const holds = (s: Shape) => !!s.site.anchors && Object.prototype.hasOwnProperty.call(s.site.anchors, name);
    const seen = new Set<Shape>();
    // Depth first, through shapes that lack it: the first one with a child that holds it let it go.
    const find = (s: Shape): { at: Shape; kid: number } | undefined => {
      for (const [kid, child] of s.kids.entries()) {
        if (seen.has(child)) continue;
        seen.add(child);
        if (holds(child)) return { at: s, kid };
        const deeper = find(child);
        if (deeper) return deeper;
      }
      return undefined;
    };
    const found = find(shape);
    if (!found) return undefined;
    if (found.kid >= found.at.firstCutter) {
      return `"${name}" is an anchor of a shape this one cuts away, and a cut keeps its base's anchors, never a cutter's. Read it from that shape: cutter.anchor("${name}").`;
    }
    let op = "shape";
    try {
      op = String((found.at.emit(found.at.kids.map((_, i) => i)) as { op?: unknown }).op ?? op);
    } catch {
      // A node that cannot be emitted outside a build is still a shape.
    }
    // An op that carries anchors lost none: the name was renamed there, as repeat numbers its copies'.
    if (CARRYING_OPS.includes(op)) return undefined;
    const method = DROPPING_OPS[op] ?? op;
    const why = MOVES_SURFACES[op] ?? "what it makes is a new shape, and where the anchor should be on it is not known";
    return (
      `"${name}" is an anchor of a shape that ${method} made this one from, and ${method} carries no anchors: ${why}. ` +
      `Read it before the ${method}, or declare it again on what ${method} returns.`
    );
  }

  /**
   * This shape moved so its frame `mine` lands on `target`, facing it: the
   * origins meet, the z axes point at each other, and the x axes agree.
   *
   * - Frames come from `anchor(name)`, `face()` or `frame()`; `mine` is
   *   read off this shape where it stands now.
   * - `plug.mate(board, "usb")` mates the anchors both name "usb": one name
   *   on both sides is their interface.
   * - Nothing is left free: `mine.turn(90)` for another quarter turn,
   *   `target.at(0, 0, 0.2)` for a gap.
   *
   * @example
   *     // a lid seated on a box: its underside onto the box's top
   *     const base = box(40, 30, 20).in(frame(), "bottom");
   *     const lid = box(40, 30, 3).at(100, 0, 0);
   *     return { base, lid: lid.mate(lid.face("-z"), base.face("+z")) };
   *
   * @remarks
   * BOSL2's attach turns the child's anchor to point at the parent's the
   * same way, and CadQuery's Axis constraint defaults to anti-parallel;
   * build123d and Assembly4 make the two frames coincide and leave the flip
   * to whoever wrote one of them. Opposing is what lets both sides keep z
   * out of the part. The named form is SolidWorks' mate references, which
   * pair by name. The moved shape keeps its anchors.
   */
  mate(mine: Frame, target: Frame): Shape;
  mate(target: Shape | ImportedPart, name: string): Shape;
  mate(mine: Frame | Shape | ImportedPart, target: Frame | string): Shape {
    const given = Array.from(arguments as ArrayLike<unknown>);
    const readsAnchors = (part: unknown): part is { anchor(name: string): Frame } =>
      part instanceof Shape || (isObject(part) && typeof (part as { anchor?: unknown }).anchor === "function");
    if (given.length === 2 && typeof target === "string" && readsAnchors(mine)) {
      return this.mate(this.anchor(target), mine.anchor(target));
    }
    const wrong = given.find((f) => !(f instanceof Frame));
    if (given.length !== 2 || wrong !== undefined || !(mine instanceof Frame) || !(target instanceof Frame)) {
      const why =
        given.length !== 2
          ? `mate takes two frames, this shape's and the one it lands on, or another shape and the anchor name the two share`
          : typeof wrong === "string"
            ? `"${wrong}" is a name: mate(board, ${JSON.stringify(wrong)}) mates the anchors both shapes name that, and two frames go this shape's first, plug.anchor(${JSON.stringify(wrong)})`
            : isLocalFrame(wrong)
              ? `one is a frame read in another's coordinates, what toLocal returns; make it a frame again with deck.toWorld(local)`
              : `frames come from anchor(name), face() and frame()`;
      const call = `.mate(${given.map((v) => (v instanceof Frame ? "a frame" : describeArgument(v))).join(", ")})`;
      throw new Error(`${why}: plug.mate(board, "usb"), plug.mate(plug.anchor("tip"), board.anchor("usb")) or lid.mate(lid.face("-z"), base.face("+z")). Got ${call}.`);
    }
    // The turn taking mine's x, y, z to the target's x, -y, -z: the target turned over about its x.
    const R: M3 = [0, 1, 2].map((i) => [0, 1, 2].map((j) => target.x[i] * mine.x[j] - target.y[i] * mine.y[j] - target.z[i] * mine.z[j])) as M3;
    const [dx, dy, dz] = sub3(target.origin, mulMV(R, mine.origin));
    return orient(this, column(R, 0), column(R, 1), column(R, 2)).at(dx, dy, dz);
  }

  /** The point of a shape's bounding box an anchor names, where the shape now stands. */
  private static anchorPoint(shape: Shape, anchor: unknown): V3 {
    const sides = anchorSides(anchor);
    if (typeof sides === "string") throw new Error(`in's anchor: ${sides}. Got .in(frame, ${describeArgument(anchor)}).`);
    const { m, t, hull } = shape.site;
    if (!hull) {
      let op = "shape";
      try {
        op = String((shape.emit(shape.kids.map((_, i) => i)) as { op?: unknown }).op ?? op);
      } catch {
        // A node that cannot be emitted outside a build is still a shape.
      }
      throw new Error(
        `in's anchor "${anchor}" needs the shape's size, which the script knows for a box, cylinder, cone, sphere, torus, an extrude or revolve of corners and rounds, and unions of them, moved or turned. ` +
          `This shape is a ${op}: give the anchor first and the ${op} after (shape.in(frame, "bottom"), then the ${op}), or place it by its origin and an .at() offset.`,
      );
    }
    const placed = hull.map((piece) => moveHull(piece, m, t));
    const reach = (d: V3) => Math.max(...placed.map((piece) => hullReach(piece, d)));
    return [0, 1, 2].map((i) => {
      const axis: V3 = [0, 0, 0];
      axis[i] = 1;
      const hi = reach(axis);
      const lo = -reach(times3(axis, -1));
      return sides[i] > 0 ? hi : sides[i] < 0 ? lo : Number.isNaN(sides[i]) ? (hi + lo) / 2 : 0;
    }) as V3;
  }

  /** Why `face()` cannot read this shape, naming what it is. */
  private static faceless(shape: Shape): string {
    let op = "shape";
    try {
      op = String((shape.emit(shape.kids.map((_, i) => i)) as { op?: unknown }).op ?? op);
    } catch {
      // A node that cannot be emitted outside a build is still a shape.
    }
    return (
      `face() reads the flat faces of a box, a cylinder's or cone's ends and an extrude, moved, turned, mirrored or scaled, cut or filleted. ` +
      `This shape is a ${op}: take the face from a shape it was made of (keep base and ask base.face("+z")). ` +
      `The faces of a union are its parts'; a face read off the built part is not available yet.`
    );
  }

  /**
   * Move the surface outward by `distance` (or inward, if negative).
   *
   * Growing also rounds every convex edge by `distance`, which is the cheapest
   * way to break sharp corners on a printed part.
   */
  offset(distance: number): Shape {
    requireSizes(".offset", "offset takes one distance in mm, positive to grow and negative to shrink: .offset(0.5)", [distance], "any");
    return new Shape(([child]) => ({ op: "offset", child, distance }), [this]);
  }

  /**
   * Hollow this out, leaving a wall of `thickness` inside the current surface.
   *
   * - `corners` is what the cavity does at an inside corner of the part:
   *   `"round"` (default) rounds it by `thickness`, so the wall is
   *   `thickness` everywhere; `"sharp"` extends the walls until they meet,
   *   so the wall thickens into the corner, as Fusion's Shell does.
   * - A step or lobe narrower than the wall leaves a round no room; it
   *   shells only with `corners: "sharp"`.
   * - A turned part hollows exactly with `revolve`'s `wall`; a lofted one
   *   with `loft`'s.
   *
   * @example extrude([[0, 0], [20, 0], [20, 5], [5, 5], [5, 20], [0, 20]], 10).shell(1, { corners: "sharp" })
   *
   * @remarks
   * The cavity is the part's inward offset, subtracted. It is measured
   * before the cut: samples over its faces must lie inside the part and no
   * nearer its boundary than `thickness`, and with round corners no further
   * either, so a fold or a dropped body is refused by name and place. Over
   * every corpus and seed part shelled by 1 mm, sharp corners built three
   * that round could not (two a fillet the round has no room on) and lost
   * nine that round builds (docs/GOTCHAS.md, "A sharp shell"), which is why
   * round is the default.
   */
  shell(thickness: number, options: { corners?: "round" | "sharp" } = {}): Shape {
    const corners = options.corners ?? "round";
    if (corners !== "round" && corners !== "sharp") {
      throw new Error(`shell's corners is "round" or "sharp", got ${JSON.stringify(options.corners)}`);
    }
    requireSizes(".shell", "shell takes the wall thickness in mm, above zero: .shell(1.2)", [thickness], "above zero");
    return Shape.keepingAnchors(
      new Shape(([child]) => (corners === "round" ? { op: "shell", child, thickness } : { op: "shell", child, thickness, corners }), [this]),
      this,
    );
  }

  /**
   * Step the roof over every hole that opens up out of a flat ceiling, so it
   * prints without support: counterbore bridging, for a bolt hole in a pocket
   * printed open side down.
   *
   * - Call it last, on the body as it prints: it follows `.printedUp()`.
   *   `up` names that axis where more operations follow.
   * - `layer` is the layer height in mm, 0.2 by default.
   * - `on` names tags: only holes whose cutter or pocket carries one are
   *   stepped.
   * - Steps only a hole inside a flat ceiling, open straight up for two
   *   layers. A slot out through its edge, or a missing wall, still hangs;
   *   `print_check` says so.
   * - Refused when there is no such hole, or one `on` names cannot be stepped.
   *
   * @example
   *     // an M3 cap screw from below: the Ø6.5 head pocket's roof has the Ø3.4 hole in it
   *     const plate = box(20, 20, 8).at(0, 0, 4);
   *     return plate.cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4)).bridgeHoles();
   *
   * @remarks
   * Also called hanging holes. A slot from wall to wall one layer up, a
   * square the next, then the hole as drawn. The steps are found on the
   * built solid: each
   * ceiling's strands are laid the way that leaves least of it hanging with
   * its holes filled in, along one of its own straight edges, the shorter
   * bridge winning a tie, and holes side by side along that way share a slot.
   * A roof under two layers thick has no room for the steps and its hole is
   * left as drawn. A slicer's counterbore bridging (OrcaSlicer, Bambu Studio)
   * bridges part of one layer or closes the hole with a skin to drill out;
   * this is the geometry, and prints the same in any slicer.
   *
   * `on` is read on the solid, like `teardropHoles`'s: a hole is named when
   * its wall or the ceiling round it carries the tag. A named hole that
   * shares a slot with one `on` does not name is refused, since the slot
   * runs through both. Under `on` the steps carry the hole's tags. An older
   * host refuses `on` by name rather than stepping every hole.
   */
  bridgeHoles(options: { on?: string | string[]; layer?: number; up?: PrintAxis | [number, number, number] } = {}): Shape {
    const on = printTrickTags("bridgeHoles", options, ["on", "layer", "up"], "step");
    const layer = options.layer ?? 0.2;
    requireSizes(".bridgeHoles", "bridgeHoles takes the printer's layer height in mm, above zero: .bridgeHoles({ layer: 0.2 })", [layer], "above zero");
    const named = options.up === undefined ? undefined : Shape.upOnThePrinter("bridgeHoles's up", options.up);
    const stepped: Shape = new Shape(
      ([child]) => {
        const up = named ?? stepped.printUp;
        const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
        return {
          op: "bridge_holes",
          child,
          layer,
          ...(!asDrawn && { up: { x: up[0], y: up[1], z: up[2] } }),
          ...(on && { on }),
        };
      },
      [this],
    );
    stepped.printUp = this.printUp;
    stepped.steppedUp = named ?? this.steppedUp;
    stepped.steppedBy = named ? "bridgeHoles" : this.steppedBy;
    return Shape.keepingAnchors(stepped, this);
  }

  /**
   * Point the roof of every round hole lying on its side, so it prints
   * without support: the teardrop, two sides at 45° tangent to the circle
   * meeting over it.
   *
   * - Call it last, on the body as it prints: the point is up `.printedUp()`,
   *   +z as drawn. `up` names that axis where more operations follow.
   * - Cut the holes first, with `holeFor()`: the circle keeps its size.
   * - `on` names tags: only holes whose cutters carry one are pointed; the
   *   rest stay round.
   * - `flat: true` ends the sides on a flat at the hole's top, where the
   *   point would not fit.
   * - Refused when no hole lies square to the way up or has room over it,
   *   and when a hole `on` names cannot be pointed.
   *
   * @example
   *     // a clevis printed as drawn: its M4 pin hole is pointed, the dowel hole under it stays round
   *     const block = box(20, 12, 16).at(0, 0, 8);
   *     const pin = holeFor("M4", 20, { through: true }).rotate("y", 90).at(10, 0, 11).tag("pin");
   *     const dowel = cylinder(1.5, 22).rotate("y", 90).at(0, 0, 4).tag("dowel");
   *     return block.cut(pin, dowel).teardropHoles({ on: "pin" });
   *
   * @remarks
   * The RepRap teardrop; `flat` is the truncated one (BOSL2 `teardrop2d`
   * with `cap_h = r`, NopSCADlib's `truncate`). The holes are found on the
   * built solid: a cylinder seen from inside, its axis square to `up`, with
   * air under its whole roof and material over it. A roof too thin for the
   * point, r·0.41 over the hole, is left as drawn, and `flat` fits under any
   * roof. The flat is 0.83 of the radius wide, a bridge the sides hold. The
   * sides are exact planes tangent to the exact circle, at 45° to the bed,
   * which `print_check` passes.
   *
   * `on` is read on the solid too: a hole is named when one of its faces
   * carries the tag, so it does not matter whether the other holes are cut
   * before the call or after it. A tag follows a face through booleans,
   * fillets and moves, not offset, shell or intersect. A tag on a whole body,
   * `.cut(bore).tag("keel")`, names every hole in it, and a hole merged from
   * two cutters on one axis is named by either one's tag. Under `on` the
   * pointed faces carry the hole's tags, so `print_check` and an edge
   * query's `on` still name the hole; a plain call tags nothing new. A named
   * hole on its side is never left as drawn: one too near the surface for
   * the point, or with no whole roof, is refused. An older host refuses `on`
   * by name rather than pointing every hole.
   */
  teardropHoles(options: { on?: string | string[]; flat?: boolean; up?: PrintAxis | [number, number, number] } = {}): Shape {
    const on = printTrickTags("teardropHoles", options, ["on", "flat", "up"], "point");
    const flat = options.flat ?? false;
    if (typeof flat !== "boolean") {
      throw new Error(`teardropHoles's flat is true or false: .teardropHoles({ flat: true }); got ${describeArgument(flat)}`);
    }
    const named = options.up === undefined ? undefined : Shape.upOnThePrinter("teardropHoles's up", options.up);
    const pointed: Shape = new Shape(
      ([child]) => {
        const up = named ?? pointed.printUp;
        const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
        return {
          op: "teardrop_holes",
          child,
          ...(flat && { flat }),
          ...(!asDrawn && { up: { x: up[0], y: up[1], z: up[2] } }),
          ...(on && { on }),
        };
      },
      [this],
    );
    pointed.printUp = this.printUp;
    pointed.steppedUp = named ?? this.steppedUp;
    pointed.steppedBy = named ? "teardropHoles" : this.steppedBy;
    return Shape.keepingAnchors(pointed, this);
  }

  /**
   * Split the shape at a plane square to the way it prints, to print it as
   * several bodies: returns what lies under the plane and what lies over it.
   *
   * - `height` is where the plane is, along +z as drawn or along `up`: the
   *   height `print_check` gives for a ceiling it flags.
   * - Return each side as a body of its own; each then prints on its own bed.
   * - A side that comes out in several pieces is several bodies:
   *   `under.pieces(4)`. Returned whole it is flagged as a body in pieces.
   * - The cut faces have to be joined again: screws, pins or glue are yours to add.
   * - Refused when the plane misses the shape.
   *
   * @example
   *     // a stool printed as its seat and the four legs under it
   *     const leg = (x, y) => cylinder(4, 30).at(x, y, 15);
   *     const stool = union(cylinder(30, 6).at(0, 0, 33), leg(15, 15), leg(-15, 15), leg(15, -15), leg(-15, -15));
   *     const [under, over] = stool.splitAt(30);
   *     const [legA, legB, legC, legD] = under.pieces(4);
   *     return { seat: over, legA, legB, legC, legD };
   *
   * @remarks
   * Each side is the shape's intersection with a slab the kernel sizes from
   * the built solid, so no box has to be drawn around the part. `up` is read
   * when `splitAt` is called: a `.printedUp()` given to a piece afterwards
   * turns that piece on the printer and leaves the cut where it was.
   */
  splitAt(height: number, options: { up?: PrintAxis | [number, number, number] } = {}): [Shape, Shape] {
    requireSizes(".splitAt", "splitAt takes the height of the plane in mm: .splitAt(3)", [height], "any");
    const up = options.up === undefined ? this.printUp : Shape.upOnThePrinter("splitAt's up", options.up);
    const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
    const side = (over: boolean): Shape => {
      const kept = new Shape(
        ([child]) => ({
          op: "split_at",
          child,
          level: height,
          ...(over && { over }),
          ...(!asDrawn && { up: { x: up[0], y: up[1], z: up[2] } }),
        }),
        [this],
      );
      kept.printUp = this.printUp;
      kept.steppedUp = this.steppedUp;
      kept.steppedBy = this.steppedBy;
      return kept;
    };
    return [side(false), side(true)];
  }

  /**
   * The separate pieces of a shape that is in several, each a shape of its
   * own: what one side of `.splitAt()` is when the cut parts it.
   *
   * - `count` is how many pieces there are; `print_check` and the refusal say.
   * - They come in order along x, then y, then z, by each piece's centre.
   * - Refused when the shape is in another number of pieces, naming it.
   *
   * @example
   *     // two posts left when a bridge is taken off its top
   *     const gate = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22));
   *     const [under, over] = gate.splitAt(20);
   *     const [left, right] = under.pieces(2);
   *     return { lintel: over, left, right };
   */
  pieces(count: number): Shape[] {
    if (!Number.isInteger(count) || count < 2) {
      throw new Error(`pieces takes how many pieces the shape is in, 2 or more: .pieces(2); got ${describeArgument(count)}`);
    }
    return Array.from({ length: count }, (_, index) => {
      const piece = new Shape(([child]) => ({ op: "piece", child, index, of: count }), [this]);
      piece.printUp = this.printUp;
      piece.steppedUp = this.steppedUp;
      piece.steppedBy = this.steppedBy;
      return piece;
    });
  }

  /** The `up` a print trick was given by name, to hold against how its body prints. */
  private steppedUp?: [number, number, number];

  /** Which trick that was: `bridgeHoles` or `teardropHoles`. */
  private steppedBy?: string;

  /** @internal */
  get steppedByName(): string | undefined {
    return this.steppedBy;
  }

  /** @internal */
  get steppedUpDirection(): [number, number, number] | undefined {
    return this.steppedUp;
  }

  /**
   * This surface made a solid `thickness` mm thick, measured square to the
   * surface: Fusion's Thicken. The way to print, fillet or cut a surface.
   *
   * - `side`: `"both"` (default) centres the wall on the surface, `"out"`
   *   grows it on the normal side, `"in"` on the other.
   * - The normal is to the right of the curve's direction of travel (seen
   *   from +Z for an extrude or a loft): outward for an anticlockwise curve.
   * - Reports the measured thickness as `thickened_mm: { min, max }`; more
   *   than 1 % off anywhere is refused.
   * - Refused where the surface bends tighter than `thickness` on the growing
   *   side (the radius is in the message), and at a crease between faces.
   *
   * @example
   *     // a radius-40 dome, 2 mm thick inward: 2/3 · π · (40³ − 38³) = 19,117 mm³
   *     return surfaceRevolve([[40, 0], { through: [40 * Math.SQRT1_2, 40 * Math.SQRT1_2] }, [0, 40]]).thicken(2, { side: "in" });
   *
   * @remarks
   * The kernel offsets the surface exactly; the solid is then measured along
   * the normal at a grid of points on every face. A crease has no single
   * offset, so it is refused rather than mitred.
   */
  thicken(thickness: number, options: { side?: "both" | "out" | "in" } = {}): Shape {
    if (!(typeof thickness === "number" && Number.isFinite(thickness) && thickness > 0)) {
      throw new Error(`thicken takes a positive thickness in mm; got ${JSON.stringify(thickness)}`);
    }
    const side = options.side ?? "both";
    if (!["both", "out", "in"].includes(side)) {
      throw new Error(`thicken's side is "both", "out" or "in"; got ${JSON.stringify(side)}`);
    }
    return new Shape(([child]) => ({ op: "thicken", child, thickness, ...(side !== "both" ? { side } : {}) }), [this]);
  }

  /**
   * This surface cut by a tool, keeping the pieces on one side: Fusion's
   * Trim. `keep` depends on the tool (see `TrimKeep`).
   *
   * - A solid tool: `keep: "inside"` or `"outside"`.
   * - A surface tool: `"front"` (its normal side) or `"back"`. It must reach
   *   right across this surface.
   * - A plane, `{ plane: { point: [x, y, z], normal: [x, y, z] } }`:
   *   `"above"` (where the normal points) or `"below"`.
   * - To trim by a curve, trim by `surfaceExtrude(curve, h)` or an extruded
   *   solid.
   * - A tool that misses, or keeps all or none of the surface, is refused.
   *   To keep every piece, use `.split(tool)`.
   *
   * @example
   *     // a 40 × 40 sheet on y = 0, less the strip a radius-10 rod passes: 800 mm²
   *     return surfaceExtrude([[-20, 0], [20, 0]], 40).trim(cylinder(10, 100), { keep: "outside" });
   * @example surfaceExtrude([[-20, 0], [20, 0]], 40).trim({ plane: { point: [0, 0, 10], normal: [0, 0, 1] } }, { keep: "above" })  // 40 × 10
   */
  trim(tool: Shape | { plane: { point: PathPoint; normal: PathPoint } }, options: { keep: TrimKeep }): Shape {
    const keep = options?.keep;
    if (!["inside", "outside", "above", "below", "front", "back"].includes(keep)) {
      throw new Error(
        `trim needs { keep }: "inside" or "outside" a solid tool, "front" or "back" of a surface tool, "above" or "below" a plane; got ${JSON.stringify(keep)}. To cut without removing anything, use .split(tool)`,
      );
    }
    return Shape.cutting(trimBy(this, tool, keep));
  }

  /**
   * This surface cut along a tool, keeping every piece: Fusion's Split Face.
   *
   * - The tool is a solid, a surface or a plane, as `trim` takes.
   * - The pieces stay joined along the cut, as separate faces that a
   *   selector or a later trim can tell apart.
   *
   * @example
   *     // one 40 × 40 sheet as two 800 mm² faces, split at x = 0
   *     return surfaceExtrude([[-20, 0], [20, 0]], 40).split({ plane: { point: [0, 0, 0], normal: [1, 0, 0] } });
   */
  split(tool: Shape | { plane: { point: PathPoint; normal: PathPoint } }): Shape {
    return Shape.cutting(trimBy(this, tool, "both"));
  }

  /**
   * A new surface `distance` mm from this one along its normal: Fusion's
   * Offset Surface.
   *
   * - Negative `distance` moves against the normal (see `thicken` for which
   *   way the normal points).
   * - Reports the measured distance as `offset_mm: { min, max }`.
   * - Refused where the surface bends tighter than `distance` on the side it
   *   moves toward.
   *
   * @example
   *     // a radius-40 dome moved 5 mm out: 2π · 45² = 12,723 mm²
   *     return surfaceRevolve([[40, 0], { through: [40 * Math.SQRT1_2, 40 * Math.SQRT1_2] }, [0, 40]]).offsetSurface(5);
   */
  offsetSurface(distance: number): Shape {
    if (!(typeof distance === "number" && Number.isFinite(distance) && distance !== 0)) {
      throw new Error(`offsetSurface takes a non-zero distance in mm; got ${JSON.stringify(distance)}`);
    }
    return new Shape(([child]) => ({ op: "offset_surface", child, distance }), [this]);
  }

  /**
   * The edges a selector matches, for a fillet, chamfer or patch to act on.
   *
   * - The selector is required: `.edges()` alone is refused, not read as
   *   every edge. `{ dihedral: "convex" }` is every outside edge.
   * - A string measures against the whole part: `>Z` is the edges furthest
   *   in +Z, `|Z` the straight edges parallel to Z, joined by `and`.
   * - An `EdgeQuery` object narrows by feature (`on`, `between`), corner
   *   angle, curve kind or length.
   * - `.expect({ count })` turns a change in how many edges match into a
   *   build error.
   *
   * @example
   *     // a 20 mm cube with all 12 edges rounded 2 mm: 16³ + 6·16²·2 + 3π·2²·16 + (4/3)π·2³ = 7,805 mm³
   *     return box(20, 20, 20).edges({ dihedral: "convex" }).expect({ count: 12 }).fillet(2);
   *
   * @remarks
   * The selector is intentionally source-facing and is resolved anew on every
   * build. The viewport's `edge@…` IDs are useful for inspection during one
   * evaluation, but are never a durable script reference.
   */
  edges(selector: EdgeSelector): EdgeSelection {
    assertEdgeSelector(selector, "edges()", (s) => `.edges(${s})`);
    return new EdgeSelection(this, selector);
  }

  /**
   * The corners a selector matches, for a treatment of every edge meeting
   * there.
   *
   * - The selector is required: `.vertices()` alone is refused, not read as
   *   every corner. To round every outside edge, use
   *   `.edges({ dihedral: "convex" })`.
   * - `>X and >Y and >Z` is the corner furthest in +X, +Y and +Z. Vertex
   *   strings take only `>` and `<` terms.
   *
   * @example
   *     // one corner of a 20 mm cube rounded 2 mm: 8000 − 3·18·(4 − π) − (8 − (4/3)π) = 7,950 mm³
   *     return box(20, 20, 20).vertices(">X and >Y and >Z").fillet(2);
   *
   * @remarks
   * The exact backend expands each selected vertex to its incident edge set;
   * it never stores a transient viewport vertex ID in the graph.
   */
  vertices(selector: VertexSelector): VertexSelection {
    assertVertexSelector(selector);
    return new VertexSelection(this, selector);
  }

  /** Round the edges matched by an authored selector. Either order: `.fillet(">Z", 2)` is `.fillet(2, ">Z")`. */
  fillet(radius: number, selector: EdgeSelector, expectation?: EdgeExpectation, options?: FilletOptions, source?: SourceLocation): Shape;
  fillet(selector: EdgeSelector, radius: number, expectation?: EdgeExpectation, options?: FilletOptions, source?: SourceLocation): Shape;
  fillet(
    first: number | EdgeSelector,
    second: EdgeSelector | number,
    expectation?: EdgeExpectation,
    options?: FilletOptions,
    source = treatmentSource("fillet"),
  ): Shape {
    const [radius, selector] = sizeFirst(first, second);
    assertTreatmentSelector(selector, "fillet", radius);
    if (expectation) assertEdgeExpectation(expectation);
    assertFilletOptions(options);
    return new Shape(
      ([child]) => ({ op: "fillet", child, radius, selector, expect: expectation, recipe: options }),
      [this],
      undefined,
      { kind: "fillet", source },
      { expectation, rebuild: (e) => this.fillet(radius, selector, e, options, source) },
    );
  }

  /**
   * Bevel the edges matched by an authored selector. Either order: `.chamfer(">Z", 1)` is `.chamfer(1, ">Z")`.
   *
   * - Unequal legs go last: `.chamfer(1.2, "<Z", { face: "-z", other: 0.4 })`, as on `.edges(...).chamfer`.
   */
  chamfer(distance: number, selector: EdgeSelector, expectation?: EdgeExpectation | ChamferOptions, options?: ChamferOptions, source?: SourceLocation): Shape;
  chamfer(selector: EdgeSelector, distance: number, expectation?: EdgeExpectation | ChamferOptions, options?: ChamferOptions, source?: SourceLocation): Shape;
  chamfer(
    first: number | EdgeSelector,
    second: EdgeSelector | number,
    third?: EdgeExpectation | ChamferOptions,
    fourth?: ChamferOptions,
    source = treatmentSource("chamfer"),
  ): Shape {
    const [distance, selector] = sizeFirst(first, second);
    assertTreatmentSelector(selector, "chamfer", distance);
    const [expectation, options] =
      fourth === undefined && isChamferOptions(third) ? [undefined, third] : [third as EdgeExpectation | undefined, fourth];
    if (expectation) assertEdgeExpectation(expectation);
    assertChamferOptions(options);
    return new Shape(
      ([child]) => ({ op: "chamfer", child, distance, selector, expect: expectation, ...chamferFields(options) }),
      [this],
      undefined,
      { kind: "chamfer", source },
      { expectation, rebuild: (e) => this.chamfer(distance, selector, e, options, source) },
    );
  }

  /** @internal Round the edge set incident to selected corner vertices. */
  filletVertices(
    radius: number,
    vertices: VertexSelector,
    expectation?: EdgeExpectation,
    options?: FilletOptions,
    source = treatmentSource("fillet"),
  ): Shape {
    assertVertexSelector(vertices);
    if (expectation) assertEdgeExpectation(expectation);
    assertFilletOptions(options);
    return new Shape(
      ([child]) => ({ op: "fillet", child, radius, vertices, expect: expectation, recipe: options }),
      [this],
      undefined,
      { kind: "fillet", source },
      { expectation, rebuild: (e) => this.filletVertices(radius, vertices, e, options, source) },
    );
  }

  /** @internal Bevel the edge set incident to selected corner vertices. */
  chamferVertices(
    distance: number,
    vertices: VertexSelector,
    expectation?: EdgeExpectation,
    options?: ChamferOptions,
    source = treatmentSource("chamfer"),
  ): Shape {
    assertVertexSelector(vertices);
    if (expectation) assertEdgeExpectation(expectation);
    assertChamferOptions(options);
    return new Shape(
      ([child]) => ({ op: "chamfer", child, distance, vertices, expect: expectation, ...chamferFields(options) }),
      [this],
      undefined,
      { kind: "chamfer", source },
      { expectation, rebuild: (e) => this.chamferVertices(distance, vertices, e, options, source) },
    );
  }

  /**
   * Check the fillet or chamfer just applied, as `.edges(sel).expect({ count })`
   * before it would: a build where its selector matches a different number
   * of edges fails aloud.
   *
   * - Only straight after `.fillet`, `.chamfer`, `.smooth` or `.squircle`;
   *   anywhere else it is refused.
   * - `count` is `edges` on that treatment in an evaluate_part reply.
   * - One expectation per treatment: not here and on `.edges(...)` too.
   *
   * @example
   *     // a 40 × 20 × 10 block with its 4 upright edges rounded 2 mm: 8000 − 4·10·(2² − π·2²/4) = 7,966 mm³
   *     return box(40, 20, 10).fillet(2, "|Z").expect({ count: 4 });
   */
  expect(expectation: EdgeExpectation): Shape {
    const asked = describeArgument(expectation);
    if (!this.expectable) {
      throw new Error(
        `expect(${asked}) counts the edges of a fillet or chamfer, and this shape is neither. ` +
          `Write it on the selection, before the treatment: .edges(selector).expect(${asked}).fillet(radius) — ` +
          `or straight after the .fillet(...) or .chamfer(...) it checks.`,
      );
    }
    if (this.expectable.expectation) {
      throw new Error(
        `this ${this.treatment?.kind ?? "treatment"} already expects ${describeArgument(this.expectable.expectation)}, ` +
          `written before it; keep one of the two expectations.`,
      );
    }
    assertEdgeExpectation(expectation);
    return Shape.carryMarks(this, this.expectable.rebuild(expectation));
  }

  /** Fuse this shape with the others; `{ blend: r }` rounds where they meet. */
  union(...rest: (Shape | BoolOptions)[]): Shape {
    return union(this, ...rest);
  }

  /**
   * Subtract each of `tools` from this shape, as one cut: the order they are
   * listed in does not matter. A cutter must pass through, not end on, the
   * faces it opens: make it at least 0.5 mm longer at each open end, or the
   * part keeps a sliver or fails to close.
   */
  cut(...rest: (Shape | BoolOptions)[]): Shape {
    const { shapes, opts } = split(rest);
    const kids = [this, ...shapes];
    const cut = Shape.cutting(new Shape(
      ([base, ...tools]) => ({
        op: "difference",
        base,
        tools,
        blend: opts.blend ?? 0,
      }),
      kids,
    ));
    // A cut only takes material away: the base's faces keep their planes, though not its size.
    if (!opts.blend) cut.site = { ...this.site, hull: undefined, made: this.site.made };
    else Shape.keepingAnchors(cut, this);
    return cut;
  }

  /** Keep only what this shape and the others all occupy. */
  intersect(...rest: (Shape | BoolOptions)[]): Shape {
    return intersect(this, ...rest);
  }
}

function split(args: (Shape | BoolOptions)[]): {
  shapes: Shape[];
  opts: BoolOptions;
} {
  const shapes: Shape[] = [];
  let opts: BoolOptions = {};
  for (const a of args as unknown[]) {
    if (a instanceof Shape) shapes.push(a);
    else if (a instanceof EdgeSelection || a instanceof VertexSelection) {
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
  return { shapes, opts };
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

/** A point in a revolved section: `[radius, z]`, with radius measured off +Z. */
export type SectionPoint = [number, number];

/**
 * One entry of a section, the outline `extrude`, `revolve`, `loft` and `sweep`
 * take: a list, anticlockwise, closing itself (never repeat the first corner).
 *
 * - One boundary that does not cross itself; a hole is a second shape cut out.
 * - Two corners in a row are a straight edge; between two corners at most one
 *   entry draws the stretch (after the last, the stretch back to the first).
 * - Arcs are exact circles and curves exact B-splines: never approximate a
 *   curve with short lines.
 *
 * @example
 *     // 60 × 30 plate, 4 mm corners: four rounded corners and nothing else
 *     const plate = [{ at: [-30, -15], round: 4 }, { at: [30, -15], round: 4 }, { at: [30, 15], round: 4 }, { at: [-30, 15], round: 4 }];
 *     // slot 24 long, 8 wide: straight sides end at x = ±8, each half circle
 *     // passes through its tip at x = ±12 (the chord's midpoint moved out by the radius)
 *     const slot = [[-8, -4], [8, -4], { through: [12, 0] }, [8, 4], [-8, 4], { through: [-12, 0] }];
 *     return extrude(plate, 3).cut(extrude(slot, 5));
 *
 * @remarks
 * Faces from arcs are cylinders, cones, tori and spheres. A
 * self-touching outline, an arc radius too small for its corners and a round
 * too big for its edges are refused with the numbers that would fit.
 */
export type SectionEntry =
  /** A corner, `[x, y]` (`[radius, z]` in a revolve). */
  | [number, number]
  /**
   * A corner rounded by a tangent arc of radius `round`, between two straight
   * edges. `at` is the sharp corner where the edges would meet, not where the
   * arc starts; the round trims both edges. A 40 × 20 plate with 5 mm corners
   * is exactly four entries, `{ at: [±20, ±10], round: 5 }`, anticlockwise,
   * with no plain corners.
   */
  | { at: [number, number]; round: number }
  /** A circular arc through this point, which lies on it. A full circle is two arcs between two corners. */
  | { through: [number, number] }
  /** The shorter arc of this radius, at least half the chord. Positive bulges out of the section, negative bends in. */
  | { radius: number }
  /**
   * A smooth curve through the points; `start` and `end` are its end
   * directions. `[{ spline: points }]` alone is one closed smooth curve.
   *
   * @remarks
   * A cubic parameterised by chord length, with no curvature at its ends
   * unless `start` and `end` are given.
   */
  | { spline: [number, number][]; start?: [number, number]; end?: [number, number] }
  /** Bézier control points: one is quadratic, two cubic. The curve does not pass through them. */
  | { bezier: [number, number][] }
  /**
   * A clamped B-spline with the corners as its end poles: how a STEP export's
   * poles copy in. `knots`, if given, is the full vector.
   *
   * @remarks
   * Uniform without `knots`. The full vector has poles (counting both
   * corners) + degree + 1 values, the first and last each repeated
   * degree + 1 times.
   */
  | { bspline: [number, number][]; degree?: number; knots?: number[] }
  /**
   * A smooth curve within `tolerance` mm (0.01 to 0.1) of every sampled
   * point: the entry for points that are data. The measured worst distance
   * is reported as `deviation_mm`. Alone, it is one closed smooth loop.
   *
   * @remarks
   * `spline` overshoots between dense points and `bspline` reads them as
   * control points and misses them by up to a millimetre without saying so.
   * The fit uses the fewest poles that hold the tolerance; a closed one is C2
   * where its list starts, like everywhere else. A tolerance that cannot hold,
   * or a fitted curve that crosses itself, is refused naming the tolerance
   * that would hold or the points to thin.
   */
  | { fit: [number, number][]; tolerance: number }
  /** A curve given by a formula, with its own ends: see `CurveEntry`. */
  | CurveEntry
  /** An outline stepped inward; write it as `inset(outline, by)`. */
  | { inset: SectionEntry[]; by: number };

/**
 * A section entry drawn from a formula, `curve(t)` for `t` from `from` to
 * `to`: an involute, a cam law, a spiral.
 *
 * - Its ends are `curve(from)` and `curve(to)`; it needs no corners round
 *   it, and a corner beside it is joined to that end by a straight edge.
 * - The drawn curve is within `tolerance` mm (0.001 is usual) of the function
 *   everywhere. The part reports that bound as `curve_bound_mm`;
 *   `curve_bound` is `certified` when `derivative` and `fourth` are given,
 *   else `estimated`. `deviation_mm` is a check at points, not a bound.
 * - `curve` must be smooth on the range: a cusp is two entries meeting at a
 *   corner.
 *
 * @example
 *     // a quarter circle of radius 10, certified: its fourth derivative has length 10
 *     const arc = { curve: (t) => [10 * Math.cos(t), 10 * Math.sin(t)], derivative: (t) => [-10 * Math.sin(t), 10 * Math.cos(t)], fourth: (a, b) => 10, from: 0, to: Math.PI / 2, tolerance: 0.001 };
 *     return extrude([[0, 0], arc], 5);
 *
 * @remarks
 * The kernel cannot run JavaScript, so the script evaluates the function and
 * draws it as a cubic matching its position and direction at points placed
 * where it bends, adding points until the whole curve is within the
 * tolerance. Estimated: directions come from finite differences and the error
 * is read between the points, so a feature narrower than those samples can
 * hide. Certified: each piece is within `√2 · m · h⁴ / 384` of the function
 * (the cubic Hermite remainder, `h` the piece's length in `t`), as good as the
 * `m` given. `spurGearOutline` draws its flanks this way.
 */
export type CurveEntry = {
  curve: (t: number) => [number, number];
  /** Where `t` starts; `from > to` draws the curve backwards. */
  from: number;
  to: number;
  /** The most the drawn curve may be from the function anywhere, in mm. */
  tolerance: number;
  /** The exact derivative of `curve`, `(t) => [dx, dy]`; checked against `curve`, and refused when it disagrees. */
  derivative?: (t: number) => [number, number];
  /** `(a, b) => m`: at least the length of the fourth derivative anywhere in `[a, b]`; checked against the error the script sees. */
  fourth?: (a: number, b: number) => number;
};

const SECTION_KEYS = ["at", "round", "through", "radius", "spline", "start", "end", "bezier", "bspline", "degree", "knots", "fit", "tolerance", "inset", "by", "curve", "from", "to", "derivative", "fourth"];

function isPair(value: unknown): value is [number, number] {
  return Array.isArray(value) && value.length === 2 && value.every((n) => typeof n === "number" && Number.isFinite(n));
}

/** The highest curve degree the kernel builds: OCCT's `Geom_BSplineCurve::MaxDegree`. */
const MAX_DEGREE = 25;

/** A section that is one closed curve with no corner: `[{ spline }]` or `[{ fit, tolerance }]`. */
function lone(profile: SectionEntry[]): boolean {
  return profile.length === 1 && !Array.isArray(profile[0]) && ("spline" in (profile[0] as object) || "fit" in (profile[0] as object));
}

function isCurveEntry(entry: unknown): entry is CurveEntry {
  return !!entry && typeof entry === "object" && !Array.isArray(entry) && "curve" in entry;
}

/** A value as a message shows it, NaN and Infinity included. */
function shown(value: unknown): string {
  return JSON.stringify(value, (_, v) => (typeof v === "number" && !Number.isFinite(v) ? String(v) : v)) ?? String(value);
}

/** Most pieces one `{ curve }` may be drawn in before it is refused. */
const MAX_CURVE_PIECES = 4096;

type P2 = [number, number];

/**
 * A `{ curve }` entry drawn as a C1 cubic B-spline: cubic Hermite pieces on
 * the function's own points and directions, halved until every piece is
 * within the tolerance — by the Hermite remainder when the entry certifies
 * itself, by the error seen between the points when it does not. What comes
 * back is the curve's two ends and the `bspline` entry between them, carrying
 * the bound and points of the function for the kernel to measure against.
 */
function drawCurve(entry: CurveEntry, label: string): { start: P2; end: P2; drawn: Record<string, unknown> } {
  const { curve, from, to, tolerance, derivative, fourth } = entry;
  if (typeof curve !== "function") {
    throw new Error(`${label}: curve is a function of t returning [x, y], e.g. { curve: (t) => [10 * Math.cos(t), 10 * Math.sin(t)], from: 0, to: Math.PI, tolerance: 0.001 }`);
  }
  if (!(typeof from === "number" && Number.isFinite(from) && typeof to === "number" && Number.isFinite(to)) || from === to) {
    throw new Error(`${label}: a curve runs over t from \`from\` to \`to\`, two different finite numbers; got from ${JSON.stringify(from)}, to ${JSON.stringify(to)}`);
  }
  if (!(typeof tolerance === "number" && tolerance >= 1e-6 && Number.isFinite(tolerance))) {
    throw new Error(`${label}: a curve's tolerance is the most the drawn curve may be from the function anywhere, in mm, at least 0.000001 (the kernel's own precision); usually 0.001. Got ${JSON.stringify(tolerance)}`);
  }
  for (const [key, value] of [["derivative", derivative], ["fourth", fourth]] as const) {
    if (value !== undefined && typeof value !== "function") {
      throw new Error(`${label}: ${key} is a function — derivative: (t) => [dx, dy], fourth: (a, b) => bound — or left out`);
    }
  }
  if (fourth && !derivative) {
    throw new Error(`${label}: fourth certifies a curve only beside its exact derivative; give derivative: (t) => [dx, dy] too, or drop fourth for an estimated bound`);
  }
  const certified = fourth !== undefined;
  const sign = to > from ? 1 : -1;
  const length = Math.abs(to - from);
  const tAt = (s: number) => (s >= length ? to : from + sign * s);
  const point = (s: number): P2 => {
    const t = tAt(s);
    const p = curve(t);
    if (!isPair(p)) {
      throw new Error(`${label}: curve(${t}) returned ${shown(p)}; it must return [x, y], two finite numbers, for every t from ${from} to ${to}`);
    }
    return [p[0], p[1]];
  };
  // Second-order differences that never step outside [from, to], where the
  // function may not be defined.
  const delta = 1e-6 * length;
  const differenced = (s: number): P2 => {
    const start = s - delta < 0 ? s : s + delta > length ? s - 2 * delta : s - delta;
    const weights = s - delta < 0 ? [-3, 4, -1] : s + delta > length ? [1, -4, 3] : [-1, 0, 1];
    const samples = [0, 1, 2].map((k) => point(start + k * delta));
    const along = (axis: 0 | 1) => weights.reduce((sum, w, k) => sum + w * samples[k][axis], 0) / (2 * delta);
    return [along(0), along(1)];
  };
  const slope = (s: number): P2 => {
    if (!derivative) return differenced(s);
    const t = tAt(s);
    const d = derivative(t);
    if (!isPair(d)) {
      throw new Error(`${label}: derivative(${t}) returned ${shown(d)}; it must return [dx, dy], two finite numbers`);
    }
    return [sign * d[0], sign * d[1]];
  };
  if (derivative) {
    for (const f of [0.1, 0.37, 0.5, 0.71, 0.9]) {
      const s = f * length;
      const given = slope(s);
      const seen = differenced(s);
      const scale = Math.hypot(...point(s));
      const allowed = 1e-6 * (1 + Math.hypot(...seen)) + (1e-14 * scale) / delta;
      if (Math.hypot(given[0] - seen[0], given[1] - seen[1]) > allowed) {
        throw new Error(
          `${label}: derivative(${tAt(s)}) is [${given.map((v) => sign * v).join(", ")}], but the curve itself changes at [${seen.map((v) => sign * v).join(", ")}] there. derivative must be the exact derivative of curve with respect to t`,
        );
      }
    }
  }

  const nodes = new Map<number, { p: P2; d: P2 }>();
  const node = (s: number) => {
    let n = nodes.get(s);
    if (!n) {
      n = { p: point(s), d: slope(s) };
      nodes.set(s, n);
    }
    return n;
  };
  type Piece = { s0: number; s1: number; poles: [P2, P2, P2, P2]; bound: number; check: P2[] };
  const pieces: Piece[] = [];
  const initial = certified ? 1 : 8;
  const stack: [number, number][] = [];
  for (let i = initial - 1; i >= 0; i--) {
    stack.push([(length * i) / initial, i + 1 === initial ? length : (length * (i + 1)) / initial]);
  }
  const hermite = (q: [P2, P2, P2, P2], u: number): P2 => {
    const v = 1 - u;
    const w = [v * v * v, 3 * v * v * u, 3 * v * u * u, u * u * u];
    return [
      w[0] * q[0][0] + w[1] * q[1][0] + w[2] * q[2][0] + w[3] * q[3][0],
      w[0] * q[0][1] + w[1] * q[1][1] + w[2] * q[2][1] + w[3] * q[3][1],
    ];
  };
  const probes = certified ? [0.25, 0.5, 0.75] : [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875];
  while (stack.length > 0) {
    const [s0, s1] = stack.pop()!;
    const h = s1 - s0;
    const a = node(s0);
    const b = node(s1);
    const poles: [P2, P2, P2, P2] = [
      a.p,
      [a.p[0] + (h / 3) * a.d[0], a.p[1] + (h / 3) * a.d[1]],
      [b.p[0] - (h / 3) * b.d[0], b.p[1] - (h / 3) * b.d[1]],
      b.p,
    ];
    let seen = 0;
    let seenAt = s0;
    const check: P2[] = [];
    for (const u of probes) {
      const truth = point(s0 + u * h);
      const drawn = hermite(poles, u);
      const error = Math.hypot(truth[0] - drawn[0], truth[1] - drawn[1]);
      if (error > seen) {
        seen = error;
        seenAt = s0 + u * h;
      }
      if (u === 0.25 || u === 0.5 || u === 0.75) check.push(truth);
    }
    let bound = seen;
    if (fourth) {
      const [ta, tb] = [tAt(s0), tAt(s1)].sort((x, y) => x - y);
      const m = fourth(ta, tb);
      if (!(typeof m === "number" && Number.isFinite(m) && m >= 0)) {
        throw new Error(`${label}: fourth(${ta}, ${tb}) returned ${JSON.stringify(m)}; it must return a finite number, at least 0`);
      }
      bound = (Math.SQRT2 * m * h ** 4) / 384;
      if (seen > bound * (1 + 1e-6) + 1e-12) {
        throw new Error(
          `${label}: the drawn curve is ${seen.toExponential(3)} mm from the function at t = ${tAt(seenAt)}, more than the ${bound.toExponential(3)} mm that fourth(${ta}, ${tb}) = ${m} allows. fourth must be at least the length of the fourth derivative everywhere on [a, b], and derivative the exact derivative; one of them is not`,
        );
      }
    }
    if (bound <= tolerance) {
      pieces.push({ s0, s1, poles, bound, check });
      continue;
    }
    if (pieces.length + stack.length + 2 > MAX_CURVE_PIECES || h < 1e-12 * length) {
      throw new Error(
        `${label}: the curve cannot be held within ${tolerance} mm in ${MAX_CURVE_PIECES} pieces — the piece at t = ${tAt(s0)} to ${tAt(s1)} is still ${bound.toExponential(3)} mm off. Raise the tolerance, or split the range where the curve turns sharply: a cusp or corner inside it is two curve entries meeting at a corner [x, y]`,
      );
    }
    const mid = s0 + h / 2;
    stack.push([mid, s1], [s0, mid]);
  }

  const poles: P2[] = [pieces[0].poles[0], pieces[0].poles[1]];
  const knots = [0, 0, 0, 0];
  for (let k = 0; k + 1 < pieces.length; k++) {
    poles.push(pieces[k].poles[2], pieces[k + 1].poles[1]);
    knots.push(pieces[k].s1, pieces[k].s1);
  }
  const last = pieces[pieces.length - 1];
  poles.push(last.poles[2], last.poles[3]);
  knots.push(length, length, length, length);
  // Room for rounding in the poles, which the remainder does not cover.
  const within = Math.max(...pieces.map((p) => p.bound)) + (certified ? 1e-9 : 0);
  return {
    start: poles[0],
    end: poles[poles.length - 1],
    drawn: {
      bspline: poles.slice(1, -1),
      degree: 3,
      knots,
      within,
      certified,
      check: pieces.flatMap((p) => p.check),
    },
  };
}

/**
 * A section with every `{ curve }` drawn: its two ends become corners, merged
 * with a corner beside it that is the same point, and the curve the
 * `bspline` between them.
 */
function drawCurves(profile: SectionEntry[], what: string, open = false): SectionEntry[] {
  if (!profile.some(isCurveEntry)) return profile;
  const same = (a: P2, b: P2) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= 1e-9 * Math.max(1, Math.hypot(a[0], a[1]));
  const out: SectionEntry[] = [];
  const corner = (p: P2) => {
    const previous = out[out.length - 1];
    if (!(Array.isArray(previous) && same(previous, p))) out.push(p);
  };
  for (const [i, entry] of profile.entries()) {
    if (isCurveEntry(entry)) {
      const { start, end, drawn } = drawCurve(entry, `${what} entry ${i}`);
      corner(start);
      out.push(drawn as unknown as SectionEntry);
      corner(end);
    } else if (Array.isArray(entry)) {
      corner(entry);
    } else {
      out.push(entry);
    }
  }
  const first = out[0];
  const closing = out[out.length - 1];
  if (!open && out.length > 1 && Array.isArray(first) && Array.isArray(closing) && same(first, closing)) out.pop();
  return out;
}

/**
 * Check a section's shape — the kinds of entry and their numbers — so a typo
 * reads as one here. The geometry (arcs that fit, curves that do not cross)
 * is the core's to judge, because a graph can arrive from anywhere.
 */
function checkSection(profile: SectionEntry[], what: string, example: string, open = false): SectionEntry[] {
  if (!Array.isArray(profile)) {
    throw new Error(`${what} must be a list of section entries, e.g. ${example}`);
  }
  const insetAt = profile.findIndex((entry) => entry && typeof entry === "object" && !Array.isArray(entry) && "inset" in entry);
  if (insetAt >= 0) {
    if (open) throw new Error(`${what} is open, and an inset is a closed outline; give the curve's own entries`);
    if (profile.length !== 1) {
      throw new Error(`${what} entry ${insetAt} is an inset, which is a whole section: write inset(outline, d) alone, with the corners and curves inside it`);
    }
    const e = profile[0] as { inset: SectionEntry[]; by: number };
    if (!(typeof e.by === "number" && Number.isFinite(e.by) && e.by > 0)) {
      throw new Error(`${what}: an inset steps inward by a distance in mm, more than 0; got ${JSON.stringify(e.by)}`);
    }
    return [{ inset: checkSection(e.inset, `${what}'s inset outline`, example), by: e.by }];
  }
  let corners = 0;
  let curves = 0;
  for (const [i, entry] of profile.entries()) {
    if (Array.isArray(entry)) {
      if (!isPair(entry)) {
        throw new Error(`${what} entry ${i} must be a corner [x, y] of two finite numbers; got ${JSON.stringify(entry)}`);
      }
      corners++;
      continue;
    }
    if (!entry || typeof entry !== "object") {
      throw new Error(`${what} entry ${i} is ${JSON.stringify(entry)}; an entry is a corner [x, y] or an object such as { through: [x, y] }`);
    }
    const unknown = Object.keys(entry).find((k) => !SECTION_KEYS.includes(k));
    if (unknown === "within" || unknown === "certified" || unknown === "check") {
      throw new Error(
        `${what} entry ${i}: ${unknown} is what a { curve: (t) => [x, y], from, to, tolerance } entry writes about the curve it draws, from the function itself; a script cannot state it. Give the function as a curve entry instead`,
      );
    }
    if (unknown !== undefined) {
      throw new Error(
        `${what} entry ${i} has an unknown key "${unknown}"; a section entry is [x, y], { at, round }, { through }, { radius }, { spline }, { bezier }, { bspline }, { fit, tolerance } or { curve, from, to, tolerance }`,
      );
    }
    const e = entry as Record<string, unknown>;
    if ("curve" in e) {
      const stray = Object.keys(e).find((k) => !["curve", "from", "to", "tolerance", "derivative", "fourth"].includes(k));
      if (stray !== undefined) {
        throw new Error(`${what} entry ${i}: ${stray} does not belong to a curve, which is { curve, from, to, tolerance, derivative?, fourth? }`);
      }
      curves++;
    } else if ("from" in e || "to" in e || "derivative" in e || "fourth" in e) {
      throw new Error(`${what} entry ${i}: from, to, derivative and fourth belong to a { curve: (t) => [x, y] } entry only`);
    } else if ("at" in e || "round" in e) {
      if (!isPair(e.at) || !(typeof e.round === "number" && e.round > 0)) {
        throw new Error(`${what} entry ${i}: a rounded corner is { at: [x, y], round: r } with r > 0`);
      }
      corners++;
    } else if ("through" in e) {
      if (!isPair(e.through)) throw new Error(`${what} entry ${i}: an arc is { through: [x, y] }, the point it passes through`);
    } else if ("radius" in e) {
      if (!(typeof e.radius === "number" && Number.isFinite(e.radius) && e.radius !== 0)) {
        throw new Error(`${what} entry ${i}: an arc is { radius: r } with r non-zero — positive bulges out, negative bends in`);
      }
    } else {
      const key = ["spline", "bezier", "bspline", "fit"].find((k) => k in e);
      if (!key) throw new Error(`${what} entry ${i} names no kind of entry; give through, radius, spline, bezier, bspline or fit`);
      const points = e[key];
      if (!Array.isArray(points) || !points.every(isPair)) {
        throw new Error(`${what} entry ${i}: ${key} takes a list of [x, y] points`);
      }
      if (points.length === 0 && !lone(profile)) {
        throw new Error(`${what} entry ${i}: a ${key} needs at least one point between the corners; with none it is a straight edge, so drop the entry`);
      }
      for (const tangent of ["start", "end"]) {
        if (tangent in e && (key !== "spline" || !isPair(e[tangent]))) {
          throw new Error(`${what} entry ${i}: ${tangent} is a direction [dx, dy] and belongs to a spline only`);
        }
        if (tangent in e && (e[tangent] as number[]).every((c) => c === 0)) {
          throw new Error(`${what} entry ${i}: a spline's ${tangent} direction must be a non-zero vector`);
        }
      }
      if ("knots" in e && (key !== "bspline" || !Array.isArray(e.knots) || !e.knots.every((k) => typeof k === "number" && Number.isFinite(k)))) {
        throw new Error(`${what} entry ${i}: knots is the full knot vector, a list of numbers, and belongs to a bspline only`);
      }
      if ("degree" in e && (key !== "bspline" || !Number.isInteger(e.degree) || (e.degree as number) < 1 || (e.degree as number) > MAX_DEGREE)) {
        throw new Error(`${what} entry ${i}: degree is a whole number from 1 to ${MAX_DEGREE}, usually 3, and belongs to a bspline only`);
      }
      const degree = key === "bezier" ? points.length + 1 : key === "bspline" ? ((e.degree as number | undefined) ?? 3) : 0;
      if (key === "bezier" && degree > MAX_DEGREE) {
        throw new Error(`${what} entry ${i}: a bezier of ${points.length} control points is degree ${degree}, past the ${MAX_DEGREE} the kernel builds; split it at a corner`);
      }
      if (key === "bspline" && points.length + 2 < degree + 1) {
        throw new Error(
          `${what} entry ${i}: a degree ${degree} bspline needs at least ${degree + 1} control points counting the two corners; got ${points.length + 2}. Lower the degree or add control points`,
        );
      }
      if (key === "fit" && !(typeof e.tolerance === "number" && Number.isFinite(e.tolerance) && e.tolerance > 0)) {
        throw new Error(`${what} entry ${i}: a fit is { fit: points, tolerance: t } with t the most the curve may be from any point, in mm, more than 0 — usually 0.01 to 0.1`);
      }
      if ("tolerance" in e && key !== "fit") {
        throw new Error(`${what} entry ${i}: tolerance belongs to a fit only`);
      }
    }
  }
  if (open) {
    if (curves === 0 && corners < 2 && !lone(profile)) {
      throw new Error(`${what} needs at least 2 corners, from one end of the curve to the other, e.g. ${example}`);
    }
    return drawCurves(profile, what, true);
  }
  if (curves === 0 && (corners === profile.length ? corners < 3 : corners === 0 && !lone(profile))) {
    throw new Error(
      corners === profile.length
        ? `${what} needs at least 3 corners, or corners with an arc or curve between them, e.g. ${example}`
        : `${what} has no corners; put arcs and curves between [x, y] corners, or give one { spline: points } or { fit: points, tolerance } alone for a closed smooth curve`,
    );
  }
  return drawCurves(profile, what);
}

/**
 * A closed section in the (radius, z) half-plane, revolved a full turn about Z:
 * a turned part, drawn as the shape a lathe tool leaves. The section is a list
 * of `SectionEntry`; a radiused shoulder is `{ at: [r, z], round: 1 }`.
 *
 * - Radius >= 0 everywhere on the boundary, control points included.
 * - A stepped (re-entrant) section is fine; a self-crossing one is not.
 * - `wall: t` hollows it to a turned wall `t` thick, open at both ends: a
 *   bell. `wall: { thickness, bottom: "closed" }` keeps a floor, `top:
 *   "closed"` a lid. An end that opens is a straight edge from the axis.
 *
 * @example revolve([[0, 0], [10, 0], [10, 4], { at: [6, 4], round: 1 }, [6, 12], [0, 12]])
 * @example revolve([[0, 0], [10, 0], [10, 20], [0, 20]], { wall: { thickness: 1, bottom: "closed" } })  // a cup
 *
 * @remarks
 * What a cone, countersink, stepped shaft, domed cap, O-ring gland or V-groove
 * ring is made of. The core enforces the rules, because a graph can arrive
 * from anywhere; a section crossing the axis would sweep through itself.
 *
 * A turned wall is the section minus `revolve(inset(cavity, t))`, where
 * `cavity` is the section with its axis edge moved to radius `-t`, so the
 * inset lands on the axis instead of leaving a rod there, and each open end
 * moved `2t` out, so the inset's floor or lid falls outside the part. A
 * revolved inset is the exact offset of the revolved section, because a
 * surface of revolution's normal lies in its own meridian plane; nothing
 * here approximates.
 */
export function revolve(profile: SectionEntry[], options: { wall?: WallSpec } = {}): Shape {
  const drawn = checkSection(profile, "a revolve section", "revolve([[0, -5], [4, -5], [0, 5]])");
  if (drawn.some((entry) => Array.isArray(entry) && entry[0] < 0)) {
    throw new Error("revolve section radii must be >= 0; mirror the section onto +radius");
  }
  const corners = profile.every((e) => isPair(e)) ? (profile as [number, number][]) : undefined;
  const rims: HullPart[] | undefined = corners?.map(([r, z]) =>
    r > 0 ? { arc: { centre: [0, 0, z] as V3, u: [r, 0, 0] as V3, v: [0, r, 0] as V3, from: 0, sweep: 2 * Math.PI } } : { points: [[0, 0, z] as V3] },
  );
  const turned = Shape.withFaces(new Shape(() => ({ op: "revolve", profile: drawn }), []), "revolve", [], rims);
  if (!options || typeof options !== "object") {
    throw new Error(`revolve's options are { wall }; got ${JSON.stringify(options)}`);
  }
  const extra = Object.keys(options).filter((key) => key !== "wall");
  if (extra.length > 0) {
    throw new Error(`revolve's options are { wall }; ${extra.join(", ")} is not one of them`);
  }
  const wall = wallSpec(options.wall, "a turned wall");
  if (!wall) return turned;
  // The cavity is an inset of the outline, so the outside, and its size, are the turned outline's.
  return Shape.withFaces(turned.cut(revolve(inset(turnedCavity(drawn, wall), wall.thickness))), "revolve", [], rims);
}

/**
 * The section a turned wall's cavity is the inset of: `drawn` with its axis
 * edge moved to radius `-t`, so the inset's axis edge lands on the axis, and
 * each open end moved `2t` out along its normal, so the inset's floor or lid
 * lies outside the part and the end comes out open. A closed end that is a
 * curve gets a `t` stub along its end, for the moved axis edge to meet.
 */
function turnedCavity(drawn: SectionEntry[], wall: { thickness: number; bottom: boolean; top: boolean }): SectionEntry[] {
  const t = wall.thickness;
  const n = drawn.length;
  const wrap = (i: number) => ((i % n) + n) % n;
  const cornerAt = (i: number): P2 | undefined => {
    const entry = drawn[wrap(i)];
    if (Array.isArray(entry)) return entry as P2;
    if (entry && typeof entry === "object" && "at" in entry) return (entry as { at: P2 }).at;
    return undefined;
  };
  const onAxis = (i: number) => {
    const p = cornerAt(i);
    return p !== undefined && Math.abs(p[0]) <= 1e-9;
  };
  const axis = [...Array(n).keys()].filter(onAxis);
  if (axis.length === 0) {
    throw new Error("a turned wall needs a section that reaches the axis, where its ends open; a section clear of the axis is a ring, and a hollowed ring is a sealed void");
  }
  if (axis.length === n) {
    throw new Error("a turned wall needs a section with corners off the axis");
  }
  const runs: number[][] = [];
  for (const i of axis) {
    if (onAxis(i - 1)) continue;
    const run = [i];
    while (onAxis(run[run.length - 1] + 1)) run.push(wrap(run[run.length - 1] + 1));
    runs.push(run);
  }
  if (runs.length > 1) {
    throw new Error(`a turned wall needs a section that touches the axis along one stretch; this one touches it ${runs.length} times`);
  }
  const run = runs[0];
  for (const i of run) {
    if (!Array.isArray(drawn[i])) {
      throw new Error(`a turned wall takes no round at the axis (entry ${i}); move that round off the axis`);
    }
  }
  if (run.length === 1) {
    if (wall.bottom || wall.top) {
      throw new Error(`the section meets the axis at a point, [0, ${cornerAt(run[0])![1]}], not along it, so it has no end face to open; a wall on it is { thickness: ${t}, bottom: "closed", top: "closed" }`);
    }
    return drawn;
  }

  const corners = [...Array(n).keys()].map(cornerAt).filter((p): p is P2 => p !== undefined);
  let twice = 0;
  corners.forEach((a, k) => {
    const b = corners[(k + 1) % corners.length];
    twice += a[0] * b[1] - b[0] * a[1];
  });
  // Outward is right of travel round an anticlockwise section, and Line2d
  // offsets to the left.
  const outward = (line: Line2d) => line.offset(twice > 0 ? -2 * t : 2 * t);
  const axisLine = new Line2d([-t, 0], [-t, 1]);

  const replaced = new Map<number, SectionEntry[]>();
  for (const i of run) replaced.set(i, [[-t, cornerAt(i)![1]]]);
  const first = run[0];
  const last = run[run.length - 1];
  const ends = [
    { at: first, step: -1 as const },
    { at: last, step: 1 as const },
  ].map((end) => ({ ...end, z: cornerAt(end.at)![1] }));
  const [lower, upper] = ends[0].z <= ends[1].z ? ends : [ends[1], ends[0]];
  for (const [end, open, name] of [
    [lower, wall.bottom, "bottom"],
    [upper, wall.top, "top"],
  ] as const) {
    const a = cornerAt(end.at)!;
    const c = cornerAt(end.at + end.step);
    if (c === undefined) {
      if (open) {
        throw new Error(`the section's ${name} end, from the axis at [0, ${a[1]}], is a curve, and only a straight end opens: draw it straight, or say ${name}: "closed"`);
      }
      const stub: P2 = [-t, a[1]];
      replaced.set(end.at, end.step < 0 ? [a, stub] : [stub, a]);
      continue;
    }
    // The end edge in the direction the section travels it, so that outward
    // is one side of it.
    const edge = end.step < 0 ? new Line2d(c, a) : new Line2d(a, c);
    if (!open) {
      replaced.set(end.at, [axisLine.meet(edge)]);
      continue;
    }
    const pushed = outward(edge);
    replaced.set(end.at, [axisLine.meet(pushed)]);
    const d = cornerAt(end.at + 2 * end.step);
    // The wall beyond the end's corner is straight, and meets the moved end
    // where its line does; or it is a curve, and a straight stub along its
    // tangent at the corner carries the wall out to the moved end.
    const along = d !== undefined ? new Line2d(c, d) : new Line2d(c, wallTangent(drawn[wrap(end.at + 2 * end.step)], c, end.step, name));
    let moved: P2;
    try {
      moved = pushed.meet(along);
    } catch {
      throw new Error(`the section's ${name} end runs straight through [${c.join(", ")}] into the wall; an end that opens needs a corner there`);
    }
    const entry = drawn[wrap(end.at + end.step)];
    const corner = Array.isArray(entry) ? moved : { ...(entry as { at: P2; round: number }), at: moved };
    replaced.set(wrap(end.at + end.step), d !== undefined ? [corner] : end.step < 0 ? [c, corner] : [corner, c]);
  }
  return drawn.flatMap((entry, i) => replaced.get(i) ?? [entry]);
}

/**
 * A point past `corner` along the curve's tangent there, away from the
 * curve, for the stub that carries a curved wall out to an open end: by a
 * spline's declared direction, or a bezier's or B-spline's nearest pole.
 * `step` says which end of the curve `corner` is: -1 its end, 1 its start.
 */
function wallTangent(curve: SectionEntry, corner: P2, step: -1 | 1, end: string): P2 {
  const fix = `an end that opens needs the wall to reach its corner straight, or as a spline with its direction there (start or end), a bezier or a bspline; give the curve before [${corner.join(", ")}] one of those, or put a straight stretch between them`;
  if (!curve || typeof curve !== "object" || Array.isArray(curve)) throw new Error(`the section's ${end} end: ${fix}`);
  const entry = curve as { spline?: P2[]; start?: P2; end?: P2; bezier?: P2[]; bspline?: P2[] };
  let toward: P2 | undefined;
  if (entry.spline) {
    // The curve's travel direction at the corner: arriving there at its end,
    // leaving it at its start.
    const given = step < 0 ? entry.end : entry.start;
    if (given) toward = step < 0 ? given : [-given[0], -given[1]];
  } else {
    const poles = entry.bezier ?? entry.bspline;
    if (poles && poles.length > 0) {
      const pole = step < 0 ? poles[poles.length - 1] : poles[0];
      toward = [corner[0] - pole[0], corner[1] - pole[1]];
    }
  }
  if (!toward || Math.hypot(toward[0], toward[1]) < 1e-9) throw new Error(`the section's ${end} end: ${fix}`);
  return [corner[0] + toward[0], corner[1] + toward[1]];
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

// ---------------------------------------------------------------------------
// Fasteners. The numbers a machinist knows by heart, and a script otherwise
// writes as an unchecked literal.
// ---------------------------------------------------------------------------

/** How loosely a clearance hole is drilled, per ISO 273. */
export type Fit = "close" | "normal" | "free";

/**
 * ISO metric coarse fasteners by designation, M2 to M20 (`M2_5` is M2.5), in mm:
 * `pitch` (ISO 261 coarse), `tap` drill, `close`/`normal`/`free` clearance
 * (ISO 273), `head` of a socket head cap screw (ISO 4762), `csink` of a 90°
 * countersunk screw (ISO 10642). A size not listed is refused, never guessed.
 */
export const METRIC_FASTENERS: Record<
  string,
  { pitch: number; tap: number; close: number; normal: number; free: number; head: number; csink: number }
> = {
  M2: { pitch: 0.4, tap: 1.6, close: 2.2, normal: 2.4, free: 2.6, head: 3.8, csink: 4.0 },
  M2_5: { pitch: 0.45, tap: 2.05, close: 2.7, normal: 2.9, free: 3.1, head: 4.5, csink: 5.0 },
  M3: { pitch: 0.5, tap: 2.5, close: 3.2, normal: 3.4, free: 3.6, head: 5.5, csink: 6.0 },
  M4: { pitch: 0.7, tap: 3.3, close: 4.3, normal: 4.5, free: 4.8, head: 7.0, csink: 8.0 },
  M5: { pitch: 0.8, tap: 4.2, close: 5.3, normal: 5.5, free: 5.8, head: 8.5, csink: 10.0 },
  M6: { pitch: 1, tap: 5.0, close: 6.4, normal: 6.6, free: 7.0, head: 10.0, csink: 12.0 },
  M8: { pitch: 1.25, tap: 6.8, close: 8.4, normal: 9.0, free: 10.0, head: 13.0, csink: 16.0 },
  M10: { pitch: 1.5, tap: 8.5, close: 10.5, normal: 11.0, free: 12.0, head: 16.0, csink: 20.0 },
  M12: { pitch: 1.75, tap: 10.2, close: 13.0, normal: 13.5, free: 14.5, head: 18.0, csink: 24.0 },
  M16: { pitch: 2, tap: 14.0, close: 17.0, normal: 17.5, free: 18.5, head: 24.0, csink: 32.0 },
  M20: { pitch: 2.5, tap: 17.5, close: 21.0, normal: 22.0, free: 24.0, head: 30.0, csink: 40.0 },
};

function fastener(thread: string) {
  const key = thread.trim().toUpperCase().replace(".", "_");
  const entry = METRIC_FASTENERS[key];
  if (!entry) {
    throw new Error(
      `no fastener data for ${thread}. Known sizes: ${Object.keys(METRIC_FASTENERS)
        .map((k) => k.replace("_", "."))
        .join(", ")}. Add it to METRIC_FASTENERS, or write the diameter out and say where it came from`,
    );
  }
  return entry;
}

/** The nominal diameter of a size: `"M2.5"` is 2.5. */
function threadDiameter(thread: string): number {
  return Number(thread.trim().toUpperCase().replace("M", "").replace("_", "."));
}

/** A size as a hole's name writes it: `"m2_5"` is `"M2.5"`. */
function sizeName(thread: string): string {
  return thread.trim().toUpperCase().replace("_", ".");
}

/** A length to the nearest micron, so 2.6 + 0.1 draws 2.7 and not 2.7000000000000002. */
function nearestMicron(mm: number): number {
  return Math.round(mm * 1e6) / 1e6;
}

/**
 * What a hole helper sizes a hole for: a clearance a screw passes through
 * (`"close"`, `"normal"`, `"free"`, ISO 273), a drill for a tap (`"tap"`), or
 * a pilot a thread-forming screw cuts its own thread in (`"self-tap"`).
 */
export type HoleFit = Fit | "tap" | "self-tap";

/** Every kind of hole the helpers size: a fit, or the recess a screw's head sits in. */
export type HoleKind = HoleFit | "counterbore" | "countersink";

const HOLE_FITS: HoleFit[] = ["close", "normal", "free", "tap", "self-tap"];
const HOLE_KINDS: HoleKind[] = [...HOLE_FITS, "counterbore", "countersink"];

/**
 * A thread-forming screw's pilot as a share of its diameter, for ABS, ABS/PC
 * and PS: "Design recommendations for EJOT PT screws", hole diameter d_b, in
 * Böllhoff's catalogue 8705, "Self-tapping fasteners". No table read covers
 * PLA or PETG.
 */
const SELF_TAP_OF_D = 0.8;

/**
 * The sizes whose counterbore, the head plus 1 mm, is also DIN 974-1's, as two
 * fastener suppliers' charts reproduce that paid standard (Premsa, Noramark).
 * It gives M2 4.4, M5 10, M8 15 and M10 18 where this gives 4.8, 9.5, 14 and 17.
 */
const DIN_974 = ["M2.5", "M3", "M4", "M6"];

/** The standard's diameter for a kind of hole of a size, and the standard it is from. */
function standardHole(thread: string, kind: HoleKind): { nominal: number; standard: string } {
  const entry = fastener(thread);
  switch (kind) {
    case "close":
      return { nominal: entry.close, standard: "ISO 273 fine" };
    case "normal":
      return { nominal: entry.normal, standard: "ISO 273 medium" };
    case "free":
      return { nominal: entry.free, standard: "ISO 273 coarse" };
    case "tap":
      return { nominal: entry.tap, standard: "tap drill, d − pitch" };
    case "self-tap":
      return { nominal: nearestMicron(SELF_TAP_OF_D * threadDiameter(thread)), standard: "EJOT PT for ABS, 0.8 × d" };
    case "counterbore":
      return { nominal: entry.head + 1, standard: DIN_974.includes(sizeName(thread)) ? "ISO 4762 head + 1, as DIN 974-1" : "ISO 4762 head + 1" };
    case "countersink":
      return { nominal: entry.csink, standard: "ISO 10642 head" };
  }
}

/** A tested diameter for one kind of hole on the user's printer, for `brief({ holeFits })`. */
export interface HoleFitEntry {
  /** The diameter to draw, mm: the one that worked on the user's printer. */
  diameter: number;
  /** How it was found, in the user's words: "coupon, PLA, 0.2 mm layers, 2026-12-14". */
  because: string;
}

/** What one part's brief says its printer does to holes. */
interface HoleCalibration {
  /** Added to every hole without a tested diameter: `holesPrintSmallerByMm`, where `drawHolesLarger` asks for it. */
  largerByMm?: number;
  /** By hole name, "M2 self-tap". */
  fits: Record<string, HoleFitEntry>;
}

/** Where a sized hole's diameter came from. */
type HoleFrom = "holeFits" | "holesPrintSmallerByMm" | "uncalibrated" | "written" | "coupon";

/** One hole a helper sized: what it is, the standard's size for it, and what is drawn. */
interface HoleSize {
  /** "M2 self-tap". */
  hole: string;
  nominal: number;
  standard: string;
  drawn: number;
  from: HoleFrom;
  because?: string;
  /** A brief gives this hole a tested diameter of its own for lying on its side. */
  sidewaysFit?: true;
}

/** A hole's name: its size and kind, and "sideways" for one whose axis lies on the bed. */
function holeName(thread: string, kind: HoleKind, sideways = false): string {
  return `${sizeName(thread)} ${kind}${sideways ? " sideways" : ""}`;
}

/** The first brief of `frames` to state this hole, outermost first: one printer prints an assembly, so the importer's word wins over a part's own. */
function testedFit(hole: string, calibrations: HoleCalibration[]): HoleFitEntry | undefined {
  return calibrations.find((c) => Object.prototype.hasOwnProperty.call(c.fits, hole))?.fits[hole];
}

/**
 * A hole sized for the printer the briefs describe: its tested diameter, else
 * the standard's plus the shrink a brief asks to draw, else the standard's. A
 * sideways hole with no tested diameter of its own takes the upright one's.
 */
function sizeHole(thread: string, kind: HoleKind, sideways = false, frames: ImportFrame[] = importing): HoleSize {
  const { nominal, standard } = standardHole(thread, kind);
  const hole = holeName(thread, kind, sideways);
  const calibrations = [briefHoles ?? seededHoles, ...frames.map((frame) => frame.holes ?? frame.seededHoles)].filter((c) => c !== undefined);
  const tested = testedFit(hole, calibrations) ?? testedFit(holeName(thread, kind), calibrations);
  const own = testedFit(holeName(thread, kind, true), calibrations) && { sidewaysFit: true as const };
  if (tested) return { hole, nominal, standard, drawn: tested.diameter, from: "holeFits", because: tested.because, ...own };
  const larger = calibrations.find((c) => c.largerByMm !== undefined)?.largerByMm;
  if (larger !== undefined) return { hole, nominal, standard, drawn: nearestMicron(nominal + larger), from: "holesPrintSmallerByMm", ...own };
  return { hole, nominal, standard, drawn: nominal, from: "uncalibrated", ...own };
}

/** A hole this run sized, once per name, size and source. */
interface HoleAsked extends HoleSize {
  /** A number helper returned it, so what is drawn at it has to be found. */
  asNumber: boolean;
  /** Where it was first asked for, "bodies/key.js:66", when the runner can say. */
  at?: string;
}

/** A cylinder or cone the script drew: every hole a cut can make from a size. */
interface RoundPrimitive {
  radii: number[];
  /** The hole it was drawn as, by index into {@link holesAsked}, when a helper drew it. */
  ask?: number;
  /** Its node in the graph, once built. */
  node?: number;
}

/** One sizing to check against the briefs the run ends with. */
interface Sizing {
  thread: string;
  kind: HoleKind;
  sideways: boolean;
  drawn: number;
  frames: ImportFrame[];
  hole: string;
  at?: string;
}

/** The holes this run's helpers sized. */
let holesAsked: HoleAsked[] = [];
let holesAskedAt = new Map<string, number>();
let sizings = new Map<string, Sizing>();
let roundPrimitives: RoundPrimitive[] = [];
/** What the top-level part's brief says of holes, once it has been called. */
let briefHoles: HoleCalibration | undefined;
/** The brief a first run of this part stopped at, for the holes it sizes before its brief is reached. */
let seededHoles: HoleCalibration | undefined;
/** Set while a run only traces which primitives take which helper's number. */
let tracingHoles = false;
/** The holes of the last graph built, for `__parcadTakeHoles`. */
let builtHoles: SizedHole[] = [];

function forgetHoles(): void {
  holesAsked = [];
  holesAskedAt = new Map();
  sizings = new Map();
  roundPrimitives = [];
  briefHoles = undefined;
}

/** A brief's hole keys, as the helpers read them. */
function holeCalibrationOf(declared: Brief): HoleCalibration {
  const fits: Record<string, HoleFitEntry> = {};
  for (const [key, entry] of Object.entries(declared.holeFits ?? {})) fits[readHoleName(key).name] = entry;
  return { ...(declared.drawHolesLarger && { largerByMm: declared.holesPrintSmallerByMm }), fits };
}

/** Record a sized hole and return its index. */
function askHole(size: HoleSize, how: { asNumber: boolean; check?: { thread: string; kind: HoleKind; sideways: boolean } }): number {
  const key = [size.hole, size.drawn, size.from, size.because ?? ""].join("\0");
  let index = holesAskedAt.get(key);
  if (index === undefined) {
    index = holesAsked.push({ ...size, asNumber: false, ...atLine(new Error().stack) }) - 1;
    holesAskedAt.set(key, index);
  }
  holesAsked[index].asNumber ||= how.asNumber;
  if (how.check) {
    const frames = [...importing];
    const where = `${key}\0${frames.map((frame) => frame.run).join(",")}`;
    if (!sizings.has(where)) sizings.set(where, { ...how.check, drawn: size.drawn, hole: size.hole, at: holesAsked[index].at, frames });
  }
  return index;
}

/**
 * What a number helper returns for a hole: its diameter, and in a tracing run
 * that plus a signature of the hole's own, a millionth of a millimetre or
 * two, which arithmetic on the number carries into the primitive it ends in.
 * The multiples of the golden ratio keep a sum of two from passing for a third.
 */
function holeNumber(ask: number): number {
  return holesAsked[ask].drawn + (tracingHoles ? holeSignature(ask) : 0);
}

function holeSignature(ask: number): number {
  return 1e-6 * (1 + (((ask + 1) * 0.6180339887498949) % 1));
}

/** The innermost line of the script's own project in `stack`, as "file:line". */
function atLine(stack: string | undefined): { at?: string } {
  const frame = __parcadFrames(stack).find((f) => f.part === undefined);
  return frame ? { at: `${frame.file}:${frame.line}` } : {};
}

/** Note a cylinder or cone, in the order the script draws them. */
function roundPrimitive(shape: Shape, ...radii: number[]): Shape {
  return Shape.roundAs(shape, roundPrimitives.push({ radii }) - 1);
}

/** Mark a cutter a helper drew as the hole it is. */
function drawnAsHole(cutter: Shape, ask: number): Shape {
  const index = cutter.roundIndex;
  if (index !== undefined) roundPrimitives[index].ask = ask;
  return cutter;
}

/**
 * A brief that says how holes are drawn for this printer, reached after a
 * helper sized a hole without it. A runner that catches it runs the part
 * again with that brief from the start; one that does not reports the message.
 */
class HolesSizedEarly extends Error {
  constructor(
    readonly calibration: HoleCalibration,
    /** The import whose own brief it is; undefined for the part's. */
    readonly frame: ImportFrame | undefined,
    message: string,
  ) {
    super(message);
  }
}

/** Ends a tracing run where it would start to build. */
class HolesTraced extends Error {}

/**
 * Stop at a brief that would size a hole already asked for another way.
 * Stopping here and not at the end of the run is what makes the second run
 * cheap: in a project of several files only its constants have run so far.
 */
function checkHolesSizedBy(calibration: HoleCalibration, frame: ImportFrame | undefined): void {
  for (const sized of sizings.values()) {
    const now = sizeHole(sized.thread, sized.kind, sized.sideways, sized.frames);
    if (now.drawn === sized.drawn) continue;
    const message =
      `brief() says how holes are drawn for this printer, and the ${sized.hole} hole${sized.at ? ` at ${sized.at}` : ""} was sized before the brief was reached: ` +
      `Ø${sized.drawn} where the brief says Ø${now.drawn}. Call brief() before the first hole helper; in a project of several files, ` +
      `in the first file part.js imports`;
    const seeded = frame ? frame.seededHoles : seededHoles;
    if (seeded === undefined) throw new HolesSizedEarly(calibration, frame, message);
    throw new Error(`${message}. Run again with that brief from its first line it was still sized differently: does the brief read a hole's size?`);
  }
}

/**
 * @internal Run a part and build it, and find what its number helpers' holes
 * were drawn by. A brief reached after holes it sizes (in part.js below its
 * imports, say) runs the part again with that brief from its first line.
 *
 * A number cannot say which call returned it, and sizes collide (an M2
 * clearance and an M3 pilot are both 2.4), so `trace` runs the script once
 * more with every helper's number carrying a signature, and reads the
 * signatures off the radii. That run builds nothing and is thrown away.
 * `variant` is the one to build, of those the part's `partParams` declares.
 */
export function __parcadRunPart<T>(attempt: () => T, trace?: () => boolean, variant?: string): T {
  askedVariant = variant;
  seededHoles = undefined;
  tracingHoles = false;
  builtHoles = [];
  try {
    let result: T;
    try {
      result = attempt();
    } catch (e) {
      if (!(e instanceof HolesSizedEarly)) throw e;
      seededHoles = e.calibration;
      result = attempt();
    }
    if (trace) builtHoles = sizedHoles(holesAsked.some((asked) => asked.asNumber) && trace() ? tracedPrimitives(attempt) : undefined);
    return result;
  } finally {
    askedVariant = undefined;
    seededHoles = undefined;
    tracingHoles = false;
  }
}

/** @internal Whether `error` is one `__parcadRunPart` answers by running the part again: a runner lets it through. */
export function __parcadRunsAgain(error: unknown): boolean {
  return error instanceof HolesTraced || (error instanceof HolesSizedEarly && error.frame === undefined && seededHoles === undefined);
}

/** @internal The holes the part `__parcadRunPart` ran sized, with the primitives drawn at each: for the reply, beside the graph and never in it. */
export function __parcadTakeHoles(): SizedHole[] {
  const taken = builtHoles;
  builtHoles = [];
  return taken;
}

/** The radii of a run with signed numbers, primitive by primitive; undefined when it did not draw what the real run drew. */
function tracedPrimitives(attempt: () => unknown): number[][] | undefined {
  const real = { notes, notesChars, notesDropped, declaredBrief, loadedFiles, filesRunning, fileSources, topLevelDeclared, declaredVariants, holesAsked, holesAskedAt, sizings, roundPrimitives, briefHoles };
  tracingHoles = true;
  try {
    attempt();
  } catch {
    // A traced run ends at build; one that failed on its signed numbers is caught below by what it drew.
  }
  const traced = { asked: holesAsked, primitives: roundPrimitives };
  ({ notes, notesChars, notesDropped, declaredBrief, loadedFiles, filesRunning, fileSources, topLevelDeclared, declaredVariants, holesAsked, holesAskedAt, sizings, roundPrimitives, briefHoles } = real);
  importing = [];
  importCallStack = undefined;
  tracingHoles = false;
  const same =
    traced.asked.length === holesAsked.length &&
    traced.asked.every((asked, i) => asked.hole === holesAsked[i].hole && asked.drawn === holesAsked[i].drawn) &&
    traced.primitives.length === roundPrimitives.length &&
    traced.primitives.every((p, i) => p.radii.length === roundPrimitives[i].radii.length && p.radii.every((r, k) => Math.abs(r - roundPrimitives[i].radii[k]) < 1e-4));
  return same ? traced.primitives.map((p) => p.radii) : undefined;
}

/**
 * Each sized hole with the primitives drawn at it. With the radii of a traced
 * run a primitive is the hole's whose signature it carries, whatever the
 * script added to the number; without them it is the one of its size, or
 * "M2 normal or M3 self-tap" where several are.
 */
function sizedHoles(traced: number[][] | undefined): SizedHole[] {
  const drawn = new Map<string, { asks: number[]; nodes: number[]; radiusNodes: number[] }>();
  const entry = (asks: number[]) => {
    const key = asks.join(",");
    const known = drawn.get(key);
    if (known) return known;
    const made = { asks, nodes: [], radiusNodes: [] };
    drawn.set(key, made);
    return made;
  };
  holesAsked.forEach((_, ask) => entry([ask]));
  const numbers = holesAsked.map((asked, ask) => ({ asked, ask })).filter(({ asked }) => asked.asNumber);
  roundPrimitives.forEach((primitive, i) => {
    if (primitive.node === undefined) return;
    if (primitive.ask !== undefined) {
      entry([primitive.ask]).nodes.push(primitive.node);
      return;
    }
    const matching = (as: 1 | 2) =>
      numbers.filter(({ asked, ask }) =>
        primitive.radii.some((r, k) =>
          traced ? Math.abs(as * (traced[i][k] - r) - holeSignature(ask)) < 1e-11 : nearestMicron(as * r) === asked.drawn,
        ),
      );
    const asDiameter = matching(2);
    const asRadius = asDiameter.length ? [] : matching(1);
    // A cone can be two holes at once, its recess's and its screw's; a cylinder one.
    const groups = traced || primitive.radii.length > 1 ? asDiameter.map(({ ask }) => [ask]) : asDiameter.length ? [asDiameter.map(({ ask }) => ask)] : [];
    for (const asks of groups) entry(asks).nodes.push(primitive.node);
    for (const { ask } of asRadius) entry([ask]).radiusNodes.push(primitive.node);
  });
  const shared = new Set([...drawn.values()].filter((e) => e.asks.length > 1).flatMap((e) => e.asks));
  return [...drawn.values()]
    .filter((e) => e.asks.length > 1 || e.nodes.length || !shared.has(e.asks[0]))
    .map(({ asks, nodes, radiusNodes }) => {
      const all = asks.map((ask) => holesAsked[ask]);
      const [first] = all;
      return {
        hole: all.map((asked) => asked.hole).join(" or "),
        nominal_mm: first.nominal,
        standard: [...new Set(all.map((asked) => asked.standard))].join(" or "),
        drawn_mm: first.drawn,
        from: first.from,
        ...(first.because !== undefined && { because: first.because }),
        ...(first.sidewaysFit && { sideways_fit: true }),
        ...(nodes.length && { nodes }),
        ...(radiusNodes.length && { radius_nodes: radiusNodes }),
        ...(first.at !== undefined && { at: first.at }),
      };
    });
}

/** @internal A sized hole as a runner hands it to the host: `SizedHole` in `parcad-evaluation`. */
export interface SizedHole {
  hole: string;
  nominal_mm: number;
  standard: string;
  drawn_mm: number;
  from: HoleFrom;
  because?: string;
  /** The brief gives this hole a tested diameter of its own for lying on its side. */
  sideways_fit?: boolean;
  /** The primitives drawn for this hole, by index into the graph's nodes. */
  nodes?: number[];
  /** The primitives whose radius is this hole's diameter: a diameter passed as a radius. */
  radius_nodes?: number[];
  at?: string;
}

/** A size and kind of hole as a person writes it, `"M2 self-tap"`, read into its parts; refuses what names no known one. */
function readHoleName(written: string): { name: string; thread: string; kind: HoleKind; sideways: boolean } {
  const match = typeof written === "string" ? /^\s*(m\d+(?:[._]\d+)?)\s+(\S.*?)\s*$/i.exec(written) : null;
  const kinds = list(HOLE_KINDS.map((k) => `"${k}"`));
  if (!match) {
    throw new Error(
      `a hole is named by its size and kind, "M2 self-tap" or "M3 counterbore", the kind one of ${kinds}, and "sideways" after it for a hole whose axis lies on the bed; got ${describeArgument(written)}`,
    );
  }
  const thread = match[1];
  fastener(thread);
  const words = match[2].split(/\s+/);
  const last = normalize(words[words.length - 1]);
  const side = words.length > 1 && ["sideways", "horizontal", "vertical"].includes(last) ? last : undefined;
  if (side) words.pop();
  const asked = normalize(words.join(""));
  const kind = HOLE_KINDS.find((k) => normalize(k) === asked);
  if (!kind) {
    const near = byNearness(asked, HOLE_KINDS.map(normalize))[0];
    const meant = HOLE_KINDS.find((k) => normalize(k) === near);
    throw new Error(
      `"${written}" names no kind of hole${meant ? `; did you mean "${sizeName(thread)} ${meant}"?` : "."} A hole's kind is one of ${kinds}, with "sideways" after it for a hole whose axis lies on the bed`,
    );
  }
  if (side === "horizontal" || side === "vertical") {
    throw new Error(`"${written}": ${readBothWays(side)}; write "${holeName(thread, kind, true)}" for a hole lying on its side, its axis along the bed, and "${holeName(thread, kind)}" for an upright one`);
  }
  return { name: holeName(thread, kind, side !== undefined), thread, kind, sideways: side !== undefined };
}

/** Why a hole is never called horizontal or vertical here. */
function readBothWays(word: string): string {
  return `"${word}" is read both ways, as the hole's axis and, by Bambu Lab, as its opening`;
}

/** Refuse an option that says which way a hole lies in a word that is read both ways; hint at `sideways` for any other that means it. */
function sidewaysHint(who: string): (key: string) => string | undefined {
  return (key) => {
    const word = normalize(key);
    if (word === "horizontal" || word === "vertical") {
      throw new Error(`${who} has no ${word} option: ${readBothWays(word)}; write sideways: true for a hole lying on its side, its axis along the bed, and leave it out for an upright one`);
    }
    return ["onside", "lying", "onitsside"].includes(word) ? "sideways: true" : undefined;
  };
}

/** A `sideways` option as a helper takes it: true for a hole whose axis lies on the bed as it prints. */
function readSideways(options: unknown, who: string, example: string): boolean {
  if (options === undefined) return false;
  if (!isObject(options)) throw new Error(`${who}'s options are an object, ${example}; got ${describeArgument(options)}`);
  const named = unknownKeys(options, ["sideways"], sidewaysHint(who));
  if (named) throw new Error(`${who}'s options ${named}; it takes sideways, ${example}`);
  if (options.sideways !== undefined && typeof options.sideways !== "boolean") {
    throw new Error(`${who}'s sideways is true or false: true for a hole whose axis lies on the bed as it prints; got ${describeArgument(options.sideways)}`);
  }
  return options.sideways === true;
}

/** A kind of hole as a helper takes it, or the refusal naming the ones there are. */
function readFit<K extends HoleKind>(fit: unknown, who: string, fits: readonly K[]): K {
  const known = fits.find((f) => typeof fit === "string" && normalize(f) === normalize(fit));
  if (known) return known;
  const other = HOLE_KINDS.find((f) => typeof fit === "string" && normalize(f) === normalize(fit));
  if (other === "self-tap") throw new Error(`${who} sizes a hole a screw passes through; a self-tapping screw's pilot is holeDiameter("M3", "self-tap")`);
  if (other === "tap") throw new Error(`${who} sizes a hole a screw passes through; a drill for a tap is tapDrill("M3")`);
  if (other) throw new Error(`${who} cuts a screw's hole; the head's ${other} is ${other === "counterbore" ? 'counterbore("M3")' : 'countersink("M3")'}, its diameter holeDiameter("M3", "${other}")`);
  throw new Error(`${who}'s fit is one of ${list(fits.map((f) => `"${f}"`))}; got ${describeArgument(fit)}`);
}

/**
 * The diameter for a hole of a named size and kind, sized for the user's
 * printer when the part's `brief` says how it makes holes.
 *
 * - `kind`: `"close"`, `"normal"` (the default) or `"free"` clearance (ISO
 *   273), `"tap"` (a drill for a tap), `"self-tap"` (a thread-forming
 *   screw's pilot, EJOT's 0.8 × d), or the head's `"counterbore"` or
 *   `"countersink"`.
 * - `brief({ holeFits: { "M2 self-tap": { diameter, because } } })` draws
 *   that tested diameter; `drawHolesLarger: true` adds
 *   `holesPrintSmallerByMm` to the rest. The reply's `holes` measures each.
 * - It is a diameter: `cylinder(holeDiameter("M2", "self-tap") / 2, 6)`.
 *
 * @example
 *     brief({ holesPrintSmallerByMm: 0.1, drawHolesLarger: true });
 *     const pilot = holeDiameter("M2", "self-tap");   // 1.6 + 0.1
 *     return box(20, 20, 6).cut(cylinder(pilot / 2, 8).at(0, 0, 4));
 */
export function holeDiameter(thread: string, kind: HoleKind = "normal", options?: { sideways?: boolean }): number {
  const asked = readFit(kind, "holeDiameter()", HOLE_KINDS);
  const sideways = readSideways(options, "holeDiameter()", `holeDiameter("M2", "self-tap", { sideways: true })`);
  const size = sizeHole(thread, asked, sideways);
  return holeNumber(askHole(size, { asNumber: true, check: { thread, kind: asked, sideways } }));
}

/** Drill diameter for a coarse-pitch tapped hole, sized for the printer as {@link holeDiameter} is: `tapDrill("M6")` is 5.0 uncalibrated. */
export function tapDrill(thread: string): number {
  return holeDiameter(thread, "tap");
}

/** Clearance hole diameter, ISO 273, sized for the printer as {@link holeDiameter} is: `clearance("M6")` is 6.6 uncalibrated, close fit 6.4. */
export function clearance(thread: string, fit: Fit = "normal"): number {
  return holeDiameter(thread, readFit(fit, "clearance()", ["close", "normal", "free"]));
}

/**
 * Counterbore for a socket head cap screw: the diameter to bore and how deep.
 *
 * The bore is the head diameter plus 1 mm of drill clearance, sized for the
 * printer as {@link holeDiameter} is; the depth is the head height, which
 * for these screws is the thread diameter itself, and is never calibrated.
 */
export function counterbore(thread: string, options?: { sideways?: boolean }): { diameter: number; depth: number } {
  const sideways = readSideways(options, "counterbore()", `counterbore("M3", { sideways: true })`);
  const size = sizeHole(thread, "counterbore", sideways);
  const ask = askHole(size, { asNumber: true, check: { thread, kind: "counterbore", sideways } });
  return { diameter: holeNumber(ask), depth: threadDiameter(thread) };
}

/** What {@link holeFor} takes besides the size and depth. */
export interface HoleOptions {
  /** What the hole is for, `"normal"` without it: see {@link HoleFit}. */
  fit?: HoleFit;
  /** The same as `fit: "tap"`. */
  tapped?: boolean;
  /** Also clears the far face. */
  through?: boolean;
  /** A hole whose axis lies on the bed as its body prints: sized by the brief's sideways entry when it has one. */
  sideways?: boolean;
  /** A diameter written out for this one hole, mm, with `because`; the brief's calibration does not touch it. */
  diameter?: number;
  /** Where a written `diameter` came from. */
  because?: string;
}

const HOLE_OPTION_KEYS = ["fit", "tapped", "through", "sideways", "diameter", "because"];

/**
 * A hole cutter along Z for a named fastener, entering at z = 0 going down:
 * place it at the face it enters. Sized for the user's printer by
 * `brief({ holeFits })`, as {@link holeDiameter} says.
 *
 * - `fit` says what the hole is for: `"close"`, `"normal"` (the default),
 *   `"free"`, `"tap"` or `"self-tap"`; `through` also clears the far face.
 * - It overshoots the entry face by 0.5 mm. A modelled thread is `threadedHole`.
 * - A one-off size is `{ diameter, because }`, the reason in words.
 *
 * @example box(60, 30, 6).cut(holeFor("M5", 6, { through: true }).at(20, 0, 3))  // entering the top face
 *
 * @remarks
 * The cutter overshoots the entry face by 0.5 mm, and the far face with
 * `through`: a tool ending exactly on a face leaves a zero-thickness sliver,
 * and one starting on it can cost the rim a selector was going to reach.
 */
export function holeFor(thread: string, depth: number, options: HoleOptions = {}): Shape {
  if (!(depth > 0)) throw new Error("hole depth must be positive");
  if (!isObject(options)) throw new Error(`holeFor's options are an object, { fit: "self-tap", through: true }; got ${describeArgument(options)}`);
  const named = unknownKeys(options, HOLE_OPTION_KEYS, (key, value) =>
    ["kind", "type", "for", "class"].includes(normalize(key)) ? spelled("fit", value) : sidewaysHint("holeFor")(key),
  );
  if (named) throw new Error(`holeFor's options ${named}; it takes ${list(HOLE_OPTION_KEYS)}`);
  const fit = readFit(options.fit ?? "normal", "holeFor", HOLE_FITS);
  if (options.tapped && fit === "self-tap") {
    throw new Error(`holeFor was given tapped: true and fit: "self-tap"; a drill for a tap is fit: "tap", and a self-tapping screw needs no tap, so give one of them`);
  }
  const kind = options.tapped ? "tap" : fit;
  if (options.sideways !== undefined && typeof options.sideways !== "boolean") {
    throw new Error(`holeFor's sideways is true or false: true for a hole whose axis lies on the bed as it prints; got ${describeArgument(options.sideways)}`);
  }
  const sideways = options.sideways === true;
  let ask: number;
  let diameter: number;
  if (options.diameter !== undefined) {
    if (!(typeof options.diameter === "number" && options.diameter > 0 && Number.isFinite(options.diameter))) {
      throw new Error(`holeFor's diameter is a diameter in mm, above zero; got ${describeArgument(options.diameter)}`);
    }
    if (!(typeof options.because === "string" && options.because.trim())) {
      throw new Error(
        `holeFor was given diameter: ${options.diameter} and no because; a size written out says where it came from, ` +
          `{ diameter: ${options.diameter}, because: "coupon, 2026-12-14" }, or the brief states it once for every such hole: brief({ holeFits: { "${holeName(thread, kind)}": { diameter: ${options.diameter}, because } } })`,
      );
    }
    const { nominal, standard } = standardHole(thread, kind);
    diameter = options.diameter;
    ask = askHole({ hole: holeName(thread, kind, sideways), nominal, standard, drawn: diameter, from: "written", because: options.because }, { asNumber: false });
  } else {
    if (options.because !== undefined) throw new Error(`holeFor was given because and no diameter; because says where a written diameter came from, { diameter: 1.75, because: "coupon" }`);
    const size = sizeHole(thread, kind, sideways);
    diameter = size.drawn;
    ask = askHole(size, { asNumber: false, check: { thread, kind, sideways } });
  }
  const over = 0.5;
  const past = options.through ? over : 0;
  const length = depth + over + past;
  return drawnAsHole(cylinder(diameter / 2, length), ask).at(0, 0, over - length / 2);
}

/** What {@link holeCoupon} takes. */
export interface HoleCouponOptions {
  /** The holes to try, by name: "M2 self-tap", "M2 free", "M3 counterbore". */
  fits: string[];
  /** mm between one trial and the next: 0.1, the ±0.05 a pilot is held to. */
  step?: number;
  /** How far under the standard's diameter the first trial is, mm: 0. */
  below?: number;
  /** How far over it the last is, mm: 0.6. */
  above?: number;
  /** Also a row of each lying on its side, axis on the bed: true without it. */
  sideways?: boolean;
}

const COUPON_KEYS = ["fits", "step", "below", "above", "sideways"];
/**
 * How far past the standard's size a coupon goes, mm. Printers were measured
 * to take up to 0.47 off a hole (Popescu et al., 2023), and the widest pilot
 * Bambu Lab publishes over EJOT's ABS rule is 0.6: 3.00 for a BT3
 * self-tapping screw in PLA.
 */
const COUPON_ABOVE_MM = 0.6;
/** Between trials, mm: the nearest is then within the ±0.05 mm EJOT holds a pilot to (Böllhoff 8705, DELTA PT). */
const COUPON_STEP_MM = 0.1;
/** Most trials a coupon row takes: past this it is too long to print beside a part. */
const COUPON_MOST_TRIALS = 15;

/**
 * A test plate for the user to print: a row of trial holes for each hole
 * named, each a step wider, its drawn diameter engraved under it.
 *
 * - Trials run from the standard's diameter less `below` (0) to it plus
 *   `above` (0.6), `step` (0.1) apart, each measured on the built part.
 * - A second row lies on its side, axis along the bed, since such holes
 *   print another size; `sideways: false` leaves it out.
 * - The user prints it with their parts' profile, tries the real screw and
 *   says which number worked: state it in `brief({ holeFits: { "M2
 *   self-tap": { diameter, because } } })`, the side row's as "M2 self-tap
 *   sideways". Never pick one for them.
 *
 * @example return holeCoupon({ fits: ["M2 self-tap", "M3 free"] });
 *
 * @remarks
 * Each engraved glyph costs the kernel time to cut and measure, so a number
 * serves the upright and the side trial of its column, and a name its hole:
 * three holes build in about 12 s. The side row is round: a part that points
 * its sideways holes with `teardropHoles` prints them another way, and its
 * coupon would need the same trick.
 */
export function holeCoupon(options: HoleCouponOptions): Shape {
  if (!isObject(options)) throw new Error(`holeCoupon takes { fits: ["M2 self-tap", "M3 free"] }; got ${describeArgument(options)}`);
  const named = unknownKeys(options, COUPON_KEYS, (key, value) =>
    ["holes", "kinds", "names", "sizes"].includes(normalize(key)) ? spelled("fits", value) : sidewaysHint("holeCoupon")(key),
  );
  if (named) throw new Error(`holeCoupon's options ${named}; it takes ${list(COUPON_KEYS)}`);
  const { step = COUPON_STEP_MM, below = 0, above = COUPON_ABOVE_MM, sideways = true } = options;
  if (!Array.isArray(options.fits) || options.fits.length === 0) {
    throw new Error(`holeCoupon's fits names the holes to try, ["M2 self-tap", "M3 free"]; got ${describeArgument(options.fits)}`);
  }
  for (const [key, value] of [["step", step], ["below", below], ["above", above]] as const) {
    if (!(typeof value === "number" && Number.isFinite(value) && value >= 0 && (key !== "step" || value > 0))) {
      throw new Error(`holeCoupon's ${key} is mm${key === "step" ? ", above zero" : ", 0 or more"}; got ${describeArgument(value)}`);
    }
  }
  if (typeof sideways !== "boolean") throw new Error(`holeCoupon's sideways is true or false; got ${describeArgument(sideways)}`);
  const trials = Math.floor(nearestMicron((below + above) / step)) + 1;
  if (trials > COUPON_MOST_TRIALS) {
    throw new Error(`holeCoupon would draw ${trials} trials a row; at most ${COUPON_MOST_TRIALS}: a larger step, ${nearestMicron((below + above) / (COUPON_MOST_TRIALS - 1))}, keeps the range`);
  }
  const holes = options.fits.map((written) => {
    const hole = readHoleName(written);
    if (hole.sideways) {
      throw new Error(`holeCoupon's fits names "${written}"; name the upright hole, "${holeName(hole.thread, hole.kind)}", and the coupon adds its row on its side`);
    }
    const { nominal, standard } = standardHole(hole.thread, hole.kind);
    const sizes = Array.from({ length: trials }, (_, i) => nearestMicron(nominal - below + i * step));
    if (sizes[0] <= 0) throw new Error(`holeCoupon's first ${hole.name} trial would be Ø${sizes[0]}; a smaller below keeps it above zero`);
    return { ...hole, nominal, standard, sizes };
  });
  const names = holes.map((h) => h.name);
  const twice = names.find((name, i) => names.indexOf(name) !== i);
  if (twice) throw new Error(`holeCoupon's fits names ${twice} twice; name each hole once`);

  return couponPlate(holes, sideways);
}

/**
 * The coupon's plate: for each hole its name, a row of trials upright through
 * the plate, their drawn diameters, and the same trials on their side through
 * a rib behind them, column for column under the same numbers.
 */
function couponPlate(
  holes: { thread: string; kind: HoleKind; name: string; nominal: number; standard: string; sizes: number[] }[],
  withSideRows: boolean,
): Shape {
  // Each engraved glyph costs the kernel tens of milliseconds to cut and
  // measure, so a number serves both rows of its column and a name its hole.
  const NUMBER_MM = 3;
  const NAME_MM = 3;
  const ENGRAVED_MM = 0.6;
  const MARGIN_MM = 4;
  const GAP_MM = 2;
  const widest = Math.max(...holes.flatMap((h) => h.sizes));
  // Wide enough that one column's number never runs into the next.
  const pitch = Math.max(widest + 4, 12);
  const columns = holes[0].sizes.length;
  const width = columns * pitch + 2 * MARGIN_MM;
  const thickness = Math.min(8, Math.max(4, Math.ceil(2 * Math.max(...holes.map((h) => threadDiameter(h.thread))))));
  const ribThickness = (thread: string) => Math.max(2 * threadDiameter(thread), 5);
  const sideBand = (hole: (typeof holes)[number]) => (withSideRows ? Math.max(Math.max(...hole.sizes), ribThickness(hole.thread)) + GAP_MM : 0);
  const block = (hole: (typeof holes)[number]) => NAME_MM + GAP_MM + Math.max(...hole.sizes) + GAP_MM + NUMBER_MM + GAP_MM + sideBand(hole) + 2 * GAP_MM;
  const depth = holes.reduce((sum, hole) => sum + block(hole), 0) + 2 * MARGIN_MM - 2 * GAP_MM;
  let plate: Shape = box(width, depth, thickness).at(0, -depth / 2, thickness / 2);
  const cutters: Shape[] = [];
  const engraved = (words: string, size: number, x: number, y: number) => text(words, size, 2 * ENGRAVED_MM).at(x, y, thickness);
  const columnX = (column: number) => -width / 2 + MARGIN_MM + pitch * (column + 0.5);
  const trial = (hole: (typeof holes)[number], size: number, sideways: boolean, through: number) => {
    const ask = askHole(
      { hole: holeName(hole.thread, hole.kind, sideways), nominal: hole.nominal, standard: hole.standard, drawn: size, from: "coupon" },
      { asNumber: false },
    );
    return couponTrial(hole.kind, hole.thread, size, through, ask);
  };
  let y = -MARGIN_MM;
  for (const hole of holes) {
    cutters.push(engraved(hole.name, NAME_MM, 0, y - NAME_MM / 2));
    y -= NAME_MM + GAP_MM;
    const across = Math.max(...hole.sizes);
    const uprightY = y - across / 2;
    hole.sizes.forEach((size, column) => cutters.push(trial(hole, size, false, thickness).at(columnX(column), uprightY, thickness)));
    y -= across + GAP_MM;
    hole.sizes.forEach((size, column) => cutters.push(engraved(size.toFixed(2), NUMBER_MM, columnX(column), y - NUMBER_MM / 2)));
    y -= NUMBER_MM + GAP_MM;
    if (withSideRows) {
      const ribT = ribThickness(hole.thread);
      const wall = Math.max(1.6, 0.6 * threadDiameter(hole.thread));
      const ribH = across + 2 * wall;
      const band = sideBand(hole) - GAP_MM;
      const ribY = y - band / 2;
      plate = plate.union(box(width - 2 * MARGIN_MM, ribT, ribH).at(0, ribY, thickness + ribH / 2));
      // On its side a trial enters the rib's front face and runs out of its back.
      hole.sizes.forEach((size, column) =>
        cutters.push(trial(hole, size, true, ribT).rotate("x", 90).at(columnX(column), ribY - ribT / 2, thickness + wall + across / 2)),
      );
      y -= band + GAP_MM;
    }
    y -= 2 * GAP_MM;
  }
  return plate.cut(...cutters);
}

/**
 * One trial hole along Z, entering at z = 0 going down through `through` mm
 * of material: the trial diameter marked as the hole, and for a head's
 * recess the screw's own clearance under it.
 */
function couponTrial(kind: HoleKind, thread: string, trial: number, through: number, ask: number): Shape {
  const over = 0.5;
  const length = through + 2 * over;
  const bore = (diameter: number) => cylinder(diameter / 2, length).at(0, 0, over - length / 2);
  if (kind === "counterbore") {
    const recessDepth = threadDiameter(thread);
    const recess = drawnAsHole(cylinder(trial / 2, recessDepth + over), ask).at(0, 0, (over - recessDepth) / 2);
    return union(recess, bore(fastener(thread).normal));
  }
  if (kind === "countersink") {
    const r = trial / 2;
    const sink = drawnAsHole(cone(0, r + over, r + over), ask).at(0, 0, over - (r + over) / 2);
    return union(sink, bore(fastener(thread).normal));
  }
  return drawnAsHole(cylinder(trial / 2, length), ask).at(0, 0, over - length / 2);
}

/** A thread named from `METRIC_FASTENERS` ("M8", coarse pitch) or given outright. */
export type ThreadSize = string | { diameter: number; pitch: number };

/** Options shared by `threadedRod` and `threadedHole`. */
export interface ThreadOptions {
  /** `"right"` (the default, and nearly every screw) or `"left"`. */
  hand?: "right" | "left";
  /**
   * Radial allowance in mm, default 0 (the ISO basic profile). A rod shrinks
   * and a hole grows by it. A printed pair gives it to both: `c` on each sits
   * `c` apart across the flanks and `2c` at crest and root.
   *
   * @remarks
   * 0.2 is a starting point for FDM with a 0.4 mm nozzle, not a measured fit;
   * tune it on the printer. `between_bodies` reads the gap back.
   */
  clearance?: number;
  /** A fine pitch in place of the coarse one a named size carries: `{ pitch: 1 }` on "M8". */
  pitch?: number;
  /**
   * The ends finished with a 45° cone, as a bought screw's is: `true` for
   * both, or `"top"` or `"bottom"` for one. Cut square, an end is a knife edge
   * and the print check fails it.
   */
  chamfer?: boolean | "top" | "bottom";
}

/** Which of a thread's two ends `chamfer` finishes. */
function finishedEnds(chamfer: ThreadOptions["chamfer"], fn: string): { top: boolean; bottom: boolean } {
  if (chamfer === undefined || typeof chamfer === "boolean") return { top: chamfer === true, bottom: chamfer === true };
  if (chamfer === "top" || chamfer === "bottom") return { top: chamfer === "top", bottom: chamfer === "bottom" };
  throw new Error(`${fn} chamfer says which ends, true, "top" or "bottom"; got ${JSON.stringify(chamfer)}. Its size follows the thread: 45°, from just inside the root`);
}

function threadForm(size: ThreadSize, options: ThreadOptions, fn: string) {
  let diameter: number;
  let pitch: number;
  if (typeof size === "string") {
    const entry = fastener(size);
    diameter = Number(size.trim().toUpperCase().replace("M", "").replace("_", "."));
    pitch = options.pitch ?? entry.pitch;
  } else if (size && typeof size === "object") {
    diameter = size.diameter;
    pitch = options.pitch ?? size.pitch;
  } else {
    throw new Error(`${fn} takes a size such as "M8" or { diameter, pitch }; got ${JSON.stringify(size)}`);
  }
  if (!(diameter > 0) || !(pitch > 0)) {
    throw new Error(`${fn} needs a positive diameter and pitch; got diameter ${diameter}, pitch ${pitch}`);
  }
  const clearance = options.clearance ?? 0;
  if (!(clearance >= 0)) {
    throw new Error(`${fn} clearance is a radial allowance of 0 or more; got ${clearance}`);
  }
  if (options.hand !== undefined && options.hand !== "right" && options.hand !== "left") {
    throw new Error(`${fn} hand is "right" or "left"; got ${JSON.stringify(options.hand)}`);
  }
  return { diameter, pitch, clearance, hand: options.hand ?? "right" };
}

/**
 * An external ISO 68-1 thread along Z, centred on the origin like `cylinder`;
 * union a head or shank onto it. `size` is `"M8"` (coarse pitch) or
 * `{ diameter, pitch }`.
 *
 * - `chamfer` every free end: `"top"` with a head on the bottom, `true` for a
 *   stud. Cut square, the default, an end fails the print check.
 * - Leave the end a head joins square: a chamfer there is a groove.
 * - The tooth crosses +X at z = 0 of the rod's own frame. A rod and a
 *   `threadedHole` of the same size mate only when their frames are a whole
 *   number of pitches apart along Z.
 * - A nut reading **interfering** is out of phase (move it a whole pitch) or
 *   its hole stops short (place the hole's frame on the face it enters).
 *
 * @example
 *     const bolt = threadedRod("M6", 20, { clearance: 0.2, chamfer: "top" })  // frame at z = 0
 *       .union(cylinder(5, 4).at(0, 0, -12));                   // a head on the bottom end
 *     const nut = box(10, 10, 5).at(0, 0, 2.5)                  // z 0 to 5
 *       .cut(threadedHole("M6", 5, { through: true, clearance: 0.2, chamfer: true }).at(0, 0, 5));
 *     return { bolt, nut };                                      // 5 mm = 5 pitches: in phase
 *
 * @remarks
 * The basic profile: 60° flanks, a core at the basic minor diameter (6.647 mm
 * for M8), flats of P/8 at the crest and P/4 at the root. A 1/4"-20 tripod
 * screw is `threadedRod({ diameter: 6.35, pitch: 25.4 / 20 }, 9)`. A hole out
 * of phase can also be turned about Z by 360° × offset / pitch. The hole
 * cutter spans z = +0.5 down to −depth (−depth − 0.5 with `through`); moving a
 * nut off the thread fixes neither mistake. `between_bodies` reads a good pair
 * clear by the clearance across the flanks. The kernel measures every thread
 * against its closed-form volume, the cones included, and refuses one more
 * than 2e-5 off. A chamfer leaves a flat P/16 inside the root, as ISO 4753
 * draws a chamfered end, and takes 0.6 of a pitch off the full thread there.
 * Square is the default because the thread cannot tell an end a head joins
 * from a free one, and a groove under a head would be found by breaking it.
 */
export function threadedRod(size: ThreadSize, length: number, options: ThreadOptions = {}): Shape {
  if (!(length > 0)) throw new Error("threadedRod length must be positive");
  const t = threadForm(size, options, "threadedRod");
  const finished = finishedEnds(options.chamfer, "threadedRod");
  return new Shape(() => ({
    op: "thread",
    diameter: t.diameter,
    pitch: t.pitch,
    from: -length / 2,
    to: length / 2,
    ...(t.hand === "left" ? { hand: "left" } : {}),
    ...(t.clearance > 0 ? { shift: -t.clearance } : {}),
    ...(finished.bottom ? { bottom: "chamfer" } : {}),
    ...(finished.top ? { top: "chamfer" } : {}),
  }), []);
}

/**
 * The cutter for an internal screw thread along Z, entering at z = 0 going
 * down like `holeFor`: a nut, a cap, a threaded boss. Cut it, do not union it.
 * Its tooth crosses +X at the entry face, so a `threadedRod` mates a whole
 * number of pitches away along Z. A hole a machinist will tap is
 * `holeFor(size, depth, { tapped: true })`.
 *
 * - `chamfer: true` opens the mouth with a 45° cone, and the far face too with
 *   `through`; `"top"` is the mouth alone. A square mouth is a knife edge, and
 *   fails the print check wherever it is not the face on the bed.
 *
 * @example box(20, 20, 10).cut(threadedHole("M8", 10, { through: true, chamfer: true }).at(0, 0, 5))  // a nut
 *
 * @remarks
 * It cuts a bore at the minor diameter and the thread out to the major, and
 * overshoots the entry face by 0.5 mm (and the far face with `through`). The
 * cone opens to the major diameter plus P/8 at the face: for `"bottom"`, at
 * exactly `depth`, so give a through hole the depth of what it goes through.
 */
export function threadedHole(
  size: ThreadSize,
  depth: number,
  options: ThreadOptions & { through?: boolean } = {},
): Shape {
  if (!(depth > 0)) throw new Error("threadedHole depth must be positive");
  const t = threadForm(size, options, "threadedHole");
  const over = 0.5;
  const past = options.through ? over : 0;
  const finished = finishedEnds(options.chamfer, "threadedHole");
  if (options.chamfer === "bottom" && !options.through) {
    throw new Error('threadedHole chamfer: "bottom" opens the face a through hole leaves by, and this one is blind; its mouth is "top", or give it through: true');
  }
  return new Shape(() => ({
    op: "thread",
    diameter: t.diameter,
    pitch: t.pitch,
    from: -(depth + past),
    to: over,
    ...(t.hand === "left" ? { hand: "left" } : {}),
    ...(t.clearance > 0 ? { shift: t.clearance } : {}),
    ...(finished.bottom && options.through ? { bottom: { countersink: { face: -depth } } } : {}),
    ...(finished.top ? { top: { countersink: { face: 0 } } } : {}),
  }), []);
}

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
    throw new Error(`inset steps an outline inward by a distance in mm, more than 0; got ${JSON.stringify(by)}`);
  }
  const drawn = checkSection(outline, "an inset outline", "inset([[-10, -10], [10, -10], [10, 10], [-10, 10]], 1.6)");
  return [{ inset: drawn, by }];
}

/**
 * The outline of an involute spur gear for `extrude`: centred on the origin,
 * a tooth on +X, every flank certified to lie within `tolerance` mm of the
 * true involute.
 *
 * - `module` (mm) and `teeth` are required. Defaults: `pressureAngle` 20°,
 *   `addendum` `module`, `dedendum` `1.25 * module`.
 * - The part reports the flanks' proven bound as `curve_bound_mm`, with
 *   `curve_bound: "certified"`; `tolerance` (default 0.0001) is only a cap.
 * - `backlash` thins each tooth by that many mm at the pitch circle.
 * - Under 17 teeth at 20° is refused as undercut unless `profileShift`
 *   (x, in modules) is large enough; the refusal names the least.
 *
 * @example
 *     // module 2, 20 teeth, 10 mm thick, 6 mm bore
 *     return extrude(spurGearOutline({ module: 2, teeth: 20 }), 10).cut(cylinder(3, 12).at(0, 0, 5));
 * @example extrude(spurGearOutline({ module: 2, teeth: 12, profileShift: 0.3 }), 8)  // a 12-tooth pinion, shifted
 *
 * @remarks
 * The pitch radius is `module * teeth / 2`. Shifted gears mesh through
 * `spurGearPair`. A shift moves the tip and root out by `x · module` and thickens the tooth
 * by `2 · x · module · tan(pressureAngle)` at the pitch circle. Two gears
 * each thinned by `backlash` and centred at their centre distance are
 * `backlash · cos(pressureAngle)` apart between flanks.
 *
 * Every flank is a `{ curve }` entry on the involute of the base circle
 * (pitch radius · cos pressureAngle), certified by the Hermite remainder;
 * the tip and root are exact arcs. Below the base circle the flank runs
 * straight in along the radius. A hob leaves a thicker trochoid fillet there,
 * so the outline has no material a hobbed gear lacks and meshes wherever a
 * hobbed one does.
 *
 * Refused, with the numbers: a shift below
 * `dedendum / module − 0.25 − (teeth / 2) · sin²(pressureAngle)` (undercut:
 * 17.1 teeth unshifted at 20°, 11.2 at 25°), because this outline does not
 * draw an undercut root's trochoid; teeth pointed before the tip circle; and
 * teeth so thick the root has no room. Two unshifted gears mesh at
 * `module * (teeth1 + teeth2) / 2`, the second turned `180 / teeth2` when
 * its count is even; `spurGearPair` gives both for any pair.
 */
export function spurGearOutline(options: {
  module: number;
  teeth: number;
  pressureAngle?: number;
  profileShift?: number;
  addendum?: number;
  dedendum?: number;
  backlash?: number;
  tolerance?: number;
}): SectionEntry[] {
  const { module: m, teeth: z } = options ?? ({} as typeof options);
  checkGearModule(m, z, "spurGearOutline");
  return involuteGear({
    module: m,
    teeth: z,
    degrees: options.pressureAngle ?? 20,
    shift: options.profileShift ?? 0,
    addendum: options.addendum ?? m,
    dedendum: options.dedendum ?? 1.25 * m,
    backlash: options.backlash ?? 0,
    tolerance: options.tolerance ?? 1e-4,
    what: "spurGearOutline",
  });
}

/**
 * Two full-depth involute spur gears that mesh, and where to put them.
 *
 * - `teeth` is `[first, second]`, `profileShift` their shifts (default
 *   `[0, 0]`); `module`, `pressureAngle` and `tolerance` are as in
 *   `spurGearOutline`.
 * - `backlash` is the pair's play in mm: built as returned, the flanks are
 *   `backlash / 2` apart in `between_bodies`.
 * - Returns `{ centres, pressureAngle, turn, outlines }`: `centres` mm
 *   between the axes, `pressureAngle` the working one in degrees, `turn` the
 *   degrees to rotate the second gear before placing it at `[centres, 0]`.
 * - Undercut, interference and a contact ratio under 1 are refused.
 *
 * @example
 *     // 12 and 30 teeth, module 2, the pinion shifted to avoid undercut
 *     const pair = spurGearPair({ module: 2, teeth: [12, 30], profileShift: [0.3, 0], backlash: 0.1 });
 *     const pinion = extrude(pair.outlines[0], 8);
 *     const wheel = extrude(pair.outlines[1], 8).rotate("z", pair.turn).at(pair.centres, 0, 0);
 *     return { pinion, wheel };
 *
 * @remarks
 * Backlash is measured along the line of action with one pair of flanks
 * touching; each gear's teeth are thinned by half of it. Refusals carry the
 * numbers: a shift that lets the hob undercut either gear, a tip of one
 * reaching below where the other's involute starts, and a contact ratio
 * under 1, which would lose contact between one pair of teeth and the next.
 *
 * Unshifted, or shifted by opposite amounts, `centres` is
 * `module * (z1 + z2) / 2`. Otherwise the working pressure angle αw follows
 * `inv αw = inv α + 2 tan α (x1 + x2) / (z1 + z2)` and `centres` is
 * `module * (z1 + z2) / 2 · cos α / cos αw`. `turn` is `180 / teeth2` for an
 * even count and 0 for an odd one, so a space faces the first gear's tooth
 * on +X. A shifted pair's tips are both lowered by
 * `(x1 + x2 − (centres − module (z1 + z2) / 2) / module) · module`, the
 * standard tip shortening, so each tip clears the other's root by
 * `0.25 · module`.
 */
export function spurGearPair(options: {
  module: number;
  teeth: [number, number];
  profileShift?: [number, number];
  pressureAngle?: number;
  backlash?: number;
  tolerance?: number;
}): { centres: number; pressureAngle: number; turn: number; outlines: [SectionEntry[], SectionEntry[]] } {
  const { module: m, teeth } = options ?? ({} as typeof options);
  const shifts = options?.profileShift ?? [0, 0];
  if (!(Array.isArray(teeth) && teeth.length === 2)) {
    throw new Error(`spurGearPair's teeth is [first, second], the two tooth counts; got ${shown(teeth)}`);
  }
  if (!(Array.isArray(shifts) && shifts.length === 2 && shifts.every((x) => typeof x === "number" && Number.isFinite(x)))) {
    throw new Error(`spurGearPair's profileShift is [first, second], two shift coefficients (usually between -0.5 and 1); got ${shown(shifts)}`);
  }
  for (const z of teeth) checkGearModule(m, z, "spurGearPair");
  const degrees = options.pressureAngle ?? 20;
  checkPressureAngle(degrees, "spurGearPair");
  const backlash = options.backlash ?? 0;
  if (!(typeof backlash === "number" && backlash >= 0 && Number.isFinite(backlash))) {
    throw new Error(`spurGearPair's backlash is the pair's play in mm along the line of action, at least 0; got ${shown(backlash)}`);
  }
  const [z1, z2] = teeth;
  const [x1, x2] = shifts;
  for (const [z, x] of [
    [z1, x1],
    [z2, x2],
  ]) {
    checkUndercut(m, z, x, degrees, 1.25 * m, `spurGearPair's ${z}-tooth gear`);
  }
  const alpha = (degrees * Math.PI) / 180;
  const inv = (a: number) => Math.tan(a) - a;
  const target = inv(alpha) + (2 * Math.tan(alpha) * (x1 + x2)) / (z1 + z2);
  if (!(target > 0)) {
    const least = (-(z1 + z2) * inv(alpha)) / (2 * Math.tan(alpha));
    throw new Error(
      `spurGearPair: shifts ${x1} and ${x2} thin the teeth so far that they meet at no centre distance: x1 + x2 must be more than −(z1 + z2) · inv(${degrees}°) / (2 tan ${degrees}°) = ${least.toFixed(4)}. Shift one of the gears out`,
    );
  }
  // inv is increasing and convex on (0, π/2); Newton from above converges.
  let working = Math.max(alpha, Math.cbrt(3 * target)) + 0.1;
  for (let k = 0; k < 60; k++) {
    const step = (inv(working) - target) / Math.tan(working) ** 2;
    working -= step;
    if (Math.abs(step) < 1e-15) break;
  }
  if (!(working > 0 && working < Math.PI / 2 && Math.abs(inv(working) - target) < 1e-12)) {
    throw new Error(`spurGearPair: shifts ${x1} and ${x2} are too large for ${z1} and ${z2} teeth to find a working pressure angle; shift the gears less far out`);
  }
  const standard = (m * (z1 + z2)) / 2;
  const centres = (standard * Math.cos(alpha)) / Math.cos(working);
  const shortening = x1 + x2 - (centres - standard) / m;
  const tolerance = options.tolerance ?? 1e-4;
  const thinning = backlash / (2 * Math.cos(alpha));
  const gear = (z: number, x: number) =>
    involuteGear({
      module: m,
      teeth: z,
      degrees,
      shift: x,
      addendum: m * (1 - shortening),
      dedendum: 1.25 * m,
      backlash: thinning,
      tolerance,
      what: `spurGearPair's ${z}-tooth gear`,
    });
  const outlines: [SectionEntry[], SectionEntry[]] = [gear(z1, x1), gear(z2, x2)];

  const base = [z1, z2].map((z) => ((m * z) / 2) * Math.cos(alpha));
  const tips = [
    [z1, x1],
    [z2, x2],
  ].map(([z, x]) => (m * z) / 2 + m * (1 + x - shortening));
  const floors = [
    [z1, x1],
    [z2, x2],
  ].map(([z, x], i) => Math.max(base[i], (m * z) / 2 - m * (1.25 - x)));
  const line = centres * Math.sin(working);
  const reach = [0, 1].map((i) => Math.sqrt(tips[i] ** 2 - base[i] ** 2));
  for (const [i, j] of [
    [0, 1],
    [1, 0],
  ]) {
    // Where gear j's tip leaves gear i's flank, along the line of action.
    const along = line - reach[j];
    const radius = Math.sqrt(base[i] ** 2 + Math.max(0, along) ** 2);
    if (!(along >= 0 && radius >= floors[i] - 1e-9)) {
      throw new Error(
        `spurGearPair: the ${teeth[j]}-tooth gear's tip reaches the ${teeth[i]}-tooth gear ${along < 0 ? "below its base circle" : `at radius ${radius.toFixed(3)} mm, below its ${floors[i].toFixed(3)} mm root`} along the line of action, where its flank is no involute, so the teeth would jam. Shift the ${teeth[i]}-tooth gear out further, or the ${teeth[j]}-tooth gear in`,
      );
    }
  }
  const contactRatio = (reach[0] + reach[1] - line) / (Math.PI * m * Math.cos(alpha));
  if (!(contactRatio >= 1)) {
    throw new Error(
      `spurGearPair: the contact ratio of this pair is ${contactRatio.toFixed(3)}, under 1, so one pair of teeth lets go before the next takes up the load. Shift the gears less far apart (x1 + x2 is ${x1 + x2}), use more teeth, or a smaller pressureAngle`,
    );
  }
  return {
    centres,
    pressureAngle: (working * 180) / Math.PI,
    turn: z2 % 2 === 0 ? 180 / z2 : 0,
    outlines,
  };
}

function checkGearModule(m: unknown, z: unknown, what: string): void {
  if (!(typeof m === "number" && m > 0 && Number.isFinite(m))) {
    throw new Error(`${what} takes { module, teeth }: module is the reference diameter over the tooth count in mm, more than 0; got ${shown(m)}`);
  }
  if (!(typeof z === "number" && Number.isInteger(z) && z > 0)) {
    throw new Error(`${what}'s teeth is a whole number of teeth; got ${shown(z)}`);
  }
}

function checkPressureAngle(degrees: unknown, what: string): void {
  if (!(typeof degrees === "number" && degrees > 0 && degrees < 45)) {
    throw new Error(`${what}'s pressureAngle is in degrees, between 0 and 45 (usually 20); got ${shown(degrees)}`);
  }
}

/**
 * Refuse a gear whose hob would undercut it. The hob that cuts the root has a
 * straight flank that ends 0.25 · module short of it, in the rounded tip the
 * standard basic rack gives that clearance; past the point where the line of
 * action touches the base circle, that end cuts into the involute.
 */
function checkUndercut(m: number, z: number, x: unknown, degrees: number, dedendum: number, what: string): void {
  checkPressureAngle(degrees, what);
  if (!(typeof x === "number" && Number.isFinite(x))) {
    throw new Error(`${what}'s profileShift is the shift coefficient x, a number (usually between -0.5 and 1); got ${shown(x)}`);
  }
  const sin2 = Math.sin((degrees * Math.PI) / 180) ** 2;
  const flankDepth = dedendum / m - 0.25;
  const fewestShift = flankDepth - (z / 2) * sin2;
  if (x < fewestShift - 1e-12) {
    const depth = Math.abs(flankDepth - 1) < 1e-12 ? "1" : `${flankDepth} (dedendum / module − 0.25)`;
    const fewestTeeth = Math.ceil((2 * (flankDepth - x)) / sin2 - 1e-9);
    throw new Error(
      `${what}: a hob undercuts ${z} teeth at ${degrees}° unless the profile is shifted out by at least ${depth} − (${z} / 2) · sin²(${degrees}°) = ${fewestShift.toFixed(4)}, and profileShift is ${x}. The cut would remove working flank near the root, and this outline does not draw the trochoid an undercut root has, so it refuses rather than keep a flank the cutter removes. Use profileShift: ${(Math.ceil(fewestShift * 1000) / 1000).toFixed(3)} or more, ${fewestTeeth} or more teeth, or a larger pressureAngle`,
    );
  }
}

/**
 * One involute gear's outline. `addendum` and `dedendum` are the unshifted
 * tip and root depths.
 */
function involuteGear(g: {
  module: number;
  teeth: number;
  degrees: number;
  shift: number;
  addendum: number;
  dedendum: number;
  backlash: number;
  tolerance: number;
  what: string;
}): SectionEntry[] {
  const { module: m, teeth: z, degrees, shift: x, addendum, dedendum, backlash, tolerance, what } = g;
  if (!(addendum > 0 && dedendum > 0 && backlash >= 0)) {
    throw new Error(`${what}'s addendum and dedendum are mm beyond and inside the reference circle, more than 0, and backlash is at least 0; got ${addendum}, ${dedendum} and ${backlash}`);
  }
  checkUndercut(m, z, x, degrees, dedendum, what);
  const alpha = (degrees * Math.PI) / 180;
  const pitch = (m * z) / 2;
  const base = pitch * Math.cos(alpha);
  const tip = pitch + addendum + x * m;
  const root = pitch - dedendum + x * m;
  if (!(root > 0)) {
    throw new Error(`${what}'s root circle, ${dedendum} mm inside the ${pitch} mm reference radius and shifted ${x * m} mm out, reaches past the centre; make the dedendum smaller`);
  }
  const involute = (a: number) => Math.tan(a) - a;
  // Half the tooth's angular width at the base circle, and at radius r.
  const thickness = m * (Math.PI / 2 + 2 * x * Math.tan(alpha)) - backlash;
  const halfAtBase = thickness / (2 * pitch) + involute(alpha);
  const halfAt = (r: number) => (r <= base ? halfAtBase : halfAtBase - involute(Math.acos(base / r)));
  const rollAt = (r: number) => (r <= base ? 0 : Math.sqrt((r / base) ** 2 - 1));
  if (!(halfAt(tip) > 0)) {
    // The involute's half-width falls monotonically above the base circle.
    let low = Math.max(base, root);
    let high = tip;
    for (let k = 0; k < 60; k++) {
      const mid = (low + high) / 2;
      if (halfAt(mid) > 0) low = mid;
      else high = mid;
    }
    throw new Error(
      `${what}: the teeth come to a point at radius ${low.toFixed(3)} mm, inside the ${tip.toFixed(3)} mm tip circle (${(low - pitch).toFixed(3)} mm outside the reference circle); lower the addendum or the profileShift, or use more teeth`,
    );
  }
  const floor = Math.max(root, base);
  if (!(halfAt(floor) < Math.PI / z)) {
    throw new Error(`${what}: the tooth spaces close up at the ${floor.toFixed(3)} mm circle, so the teeth merge there: use a smaller dedendum or profileShift`);
  }
  const t0 = rollAt(root);
  const t1 = rollAt(tip);
  // |d⁴/dt⁴| of an involute of radius b is b·√(9 + t²), largest at the larger |t|.
  const fourth = (a: number, b: number) => base * Math.sqrt(9 + Math.max(a * a, b * b));
  const polar = (r: number, angle: number): [number, number] => [r * Math.cos(angle), r * Math.sin(angle)];
  const outline: SectionEntry[] = [];
  for (let k = 0; k < z; k++) {
    const centre = (2 * Math.PI * k) / z;
    const up = centre - halfAtBase;
    const down = centre + halfAtBase;
    if (root < base) outline.push(polar(root, up));
    outline.push({
      curve: (t) => [base * (Math.cos(up + t) + t * Math.sin(up + t)), base * (Math.sin(up + t) - t * Math.cos(up + t))],
      derivative: (t) => [base * t * Math.cos(up + t), base * t * Math.sin(up + t)],
      fourth,
      from: t0,
      to: t1,
      tolerance,
    });
    outline.push({ through: polar(tip, centre) });
    outline.push({
      curve: (t) => [base * (Math.cos(down - t) - t * Math.sin(down - t)), base * (Math.sin(down - t) + t * Math.cos(down - t))],
      derivative: (t) => [base * t * Math.cos(down - t), base * t * Math.sin(down - t)],
      fourth,
      from: t1,
      to: t0,
      tolerance,
    });
    if (root < base) outline.push(polar(root, down));
    outline.push({ through: polar(root, centre + Math.PI / z) });
  }
  return outline;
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

/** A point in an extruded outline: `[x, y]`, in the plane the shape is drawn on. */
export type OutlinePoint = [number, number];

/**
 * A closed outline in XY (a list of `SectionEntry`), given a thickness along Z.
 * Like every primitive it is centred on the origin in Z, from `-height / 2`
 * to `+height / 2`; the outline places it in X and Y.
 *
 * - `draft` leans the walls in by that many degrees going up, and needs a
 *   convex outline of straight edges: fillet the vertical edges afterwards.
 *
 * @example extrude([[-5, -5], [5, -5], { through: [10, 0] }, [5, 5], [-5, 5], { through: [-10, 0] }], 3)  // 20 × 10 slot
 *
 * @remarks
 * The drawn counterpart of `revolve`: a plate outline, a cam blank, an
 * L-bracket.
 */
export function extrude(
  profile: SectionEntry[],
  height: number,
  options: { draft?: number } = {},
): Shape {
  const drawn = checkSection(profile, "an extrude outline", "extrude([[-5, -5], [5, -5], [5, 5], [-5, 5]], 2)");
  if (!(height > 0)) throw new Error("extrude height must be positive");
  const draft = options.draft ?? 0;
  if (Math.abs(draft) >= 90) throw new Error("draft must be between -90 and 90 degrees");
  const faces = extrudeFaces(profile, height, draft);
  const ends = draft === 0 ? faces.slice(0, 2).map((f) => f.outline) : [];
  const hull = ends.length === 2 && ends.every((o) => o) ? ends.flatMap((o) => [{ points: o!.points }, ...o!.arcs.map((arc) => ({ arc }))]) : undefined;
  return Shape.withFaces(new Shape(() => ({ op: "extrude", profile: drawn, height, draft }), []), "extrude", faces, hull);
}

/**
 * Where `text` or `svgPath` goes instead of flat along X: `on: { … }`, one
 * kind per call. A solid kind wraps round the primitive of that name centred
 * on the origin, `height` thick about its surface.
 *
 * - `at` is where the middle sits, in degrees from +X anticlockwise: 90 (the
 *   top) on a circle, the start of a spiral, -90 (the front view) on a solid.
 * - On a solid each letter is projected along the surface normal at its
 *   middle; `project: "parallel"` projects all along the text's middle one.
 *
 * @example
 *     // engraved 0.6 deep round a cylinder of radius 20, facing the front
 *     return cylinder(20, 30).cut(text("PARCAD", 6, 1.2, { on: { cylinder: 20 } }));
 */
export type TextPlacement =
  /** Round a circle in XY, clockwise over the top; `flip` reads under the bottom, upright; `fit` spreads it all round. */
  | { circle: number; at?: number; flip?: boolean; fit?: boolean }
  /** From radius `spiral`, clockwise, the radius growing `pitch` mm a turn (negative winds in). */
  | { spiral: number; pitch: number; at?: number }
  /** Along a smooth curve through the points (a polyline with `smooth: false`), letters on its left; `align` puts it at the start, middle or end, `fit` along all of it. */
  | { path: [number, number][]; smooth?: boolean; flip?: boolean; fit?: boolean }
  /** Round a cylinder on Z at z = 0, reading left to right from outside; `pitch` winds the line into a helix. */
  | { cylinder: number; at?: number; pitch?: number; project?: "radial" | "parallel" }
  /** Round `cone(r1, r2, h)` at mid-height, the letters up its slope. */
  | { cone: [number, number, number]; at?: number; project?: "radial" | "parallel" }
  /** Round a sphere on the equator, or at `latitude` degrees; `latitude: 90` with `project: "parallel"` lays it across the top. */
  | { sphere: number; at?: number; latitude?: number; project?: "radial" | "parallel" }
  /** Flat on a frame, centred on its origin and reading along its x: `on: plate.face("+z")` engraves `height / 2` deep. */
  | Frame;

type V3 = [number, number, number];
type Contour = { entries: SectionEntry[]; depth: number; solid: boolean };
/** One letter (or one whole outline) to place: its contours drawn through a map from its own frame, in mm. */
type Piece = {
  contours: (at: (x: number, y: number) => [number, number]) => Contour[];
  /** Along the line from the text's anchor to the piece's middle, and up from the block's middle, mm. */
  s: number;
  v: number;
  /** How far the piece reaches from its middle, along the line and across it, mm. */
  halfWidth: number;
  halfHeight: number;
};

type PlacementKind = "circle" | "spiral" | "path" | "cylinder" | "cone" | "sphere";
/** A place in XY: where a piece's middle lands, and the angle its line runs at there. */
type Spot = { x: number; y: number; angle: number };
/** What every kind is handed: the pieces, and how the caller asked for them. */
type Layout = { pieces: Piece[]; height: number; call: string; align: "left" | "center" | "right" };
type Surface = {
  /** The frame at `s` mm along the line from the text's middle and `v` mm up from it: x along the line, y up the letters, z out of the surface. */
  frame: (s: number, v: number) => Frame;
  /** How sharply the surface bends at a frame: the radius a piece's sag is measured on. */
  radius: (f: Frame) => number;
  /** The surface runs straight up a piece (a cylinder's or cone's side), so only its width bends round it. */
  straightUp?: boolean;
  /** The solids between which the letters are kept: `height` thick about the surface, over z from `lo` to `hi`. */
  shell: (lo: number, hi: number) => { outer: Shape; inner: Shape };
};

/**
 * One way to lay pieces out: its keys, the checks its own numbers need, and
 * either where each piece goes in XY (`flat`) or the surface it wraps (`solid`).
 * Projection, the shell and the clipping are the same for every solid, so a
 * new kind is one entry here and one member of `TextPlacement`; `text` and
 * `svgPath` take it without a change.
 */
type Placement<O> = { keys: string[]; check: (on: O, say: (rule: string) => never) => void } & (
  | { flat: (on: O, layout: Layout) => (piece: Piece) => Spot }
  | { solid: (on: O, layout: Layout) => Surface }
);

const DEG = Math.PI / 180;
const positive = (value: unknown) => typeof value === "number" && value > 0 && Number.isFinite(value);

/** Middles spaced in proportion to how they were set, over `length`: the first and last at the ends, or a gap apart round a closed path. */
function spread(pieces: Piece[], length: number, closed: boolean): (p: Piece) => number {
  if (pieces.length < 2) return () => (closed ? 0 : length / 2);
  const first = pieces.reduce((a, b) => (b.s < a.s ? b : a));
  const last = pieces.reduce((a, b) => (b.s > a.s ? b : a));
  const span = last.s - first.s;
  const k = closed ? (length * (pieces.length - 1)) / pieces.length / span : (length - first.halfWidth - last.halfWidth) / span;
  const start = closed ? -(span * k) / 2 : first.halfWidth;
  return (p) => start + (p.s - first.s) * k;
}

const lineSpan = (pieces: Piece[]) => {
  const lo = Math.min(...pieces.map((p) => p.s - p.halfWidth));
  const hi = Math.max(...pieces.map((p) => p.s + p.halfWidth));
  return { lo, hi, width: hi - lo };
};

const PLACEMENTS: { [K in PlacementKind]: Placement<Extract<TextPlacement, Record<K, unknown>>> } = {
  circle: {
    keys: ["circle", "at", "flip", "fit"],
    check: (on, say) => positive(on.circle) || say("needs circle, the radius in mm above zero"),
    flat: (on, { pieces, call }) => {
      const r = on.circle;
      const flip = on.flip ?? false;
      const at = (on.at ?? (flip ? -90 : 90)) * DEG;
      const { width } = lineSpan(pieces);
      if (!on.fit && width > 2 * Math.PI * r * 0.98) throw new Error(`${call} is ${width.toFixed(1)} mm long, more than the circle's ${(2 * Math.PI * r).toFixed(1)} mm round; a smaller size or a larger circle, or fit: true`);
      const along = on.fit ? spread(pieces, 2 * Math.PI * r, true) : (p: Piece) => p.s;
      return (p) => {
        const radius = flip ? r - p.v : r + p.v;
        if (!(radius > p.halfHeight)) throw new Error(`${call} reaches past the circle's centre: a larger circle or a smaller size`);
        const theta = flip ? at + along(p) / radius : at - along(p) / radius;
        return { x: radius * Math.cos(theta), y: radius * Math.sin(theta), angle: flip ? theta + Math.PI / 2 : theta - Math.PI / 2 };
      };
    },
  },

  spiral: {
    keys: ["spiral", "pitch", "at"],
    check: (on, say) => {
      if (!positive(on.spiral)) say("needs spiral, the start radius in mm above zero");
      if (!(typeof on.pitch === "number" && Number.isFinite(on.pitch))) say("needs pitch, mm the radius grows a turn: on: { spiral: 10, pitch: 6 }");
    },
    flat: (on, { pieces, call }) => {
      const r0 = on.spiral;
      const b = on.pitch / (2 * Math.PI);
      const at = (on.at ?? 90) * DEG;
      const { lo, hi } = lineSpan(pieces);
      // Arc length along r = r0 + b·t, turning clockwise from `at`, tabulated in small steps.
      const dt = 0.25 * DEG;
      const table: { t: number; s: number }[] = [{ t: 0, s: 0 }];
      while (table[table.length - 1].s < hi - lo + 1) {
        const t = table[table.length - 1].t;
        const r = r0 + b * (t + dt / 2);
        if (!(r > 0)) throw new Error(`${call} winds into the spiral's centre: a larger start radius, a smaller pitch or a smaller size`);
        if (table.length > 400000) throw new Error(`${call}: the spiral is too long to lay out; a larger pitch`);
        table.push({ t: t + dt, s: table[table.length - 1].s + Math.hypot(r, b) * dt });
      }
      return (p) => {
        const s = p.s - lo;
        let k = 1;
        while (table[k].s < s) k++;
        const t = table[k - 1].t + ((s - table[k - 1].s) / (table[k].s - table[k - 1].s)) * dt;
        const phi = at - t;
        const r = r0 + b * t;
        const dir = Math.atan2(b * Math.sin(phi) - r * Math.cos(phi), b * Math.cos(phi) + r * Math.sin(phi));
        return { x: r * Math.cos(phi) - p.v * Math.sin(dir), y: r * Math.sin(phi) + p.v * Math.cos(dir), angle: dir };
      };
    },
  },

  path: {
    keys: ["path", "smooth", "flip", "fit"],
    check: (on, say) => (Array.isArray(on.path) && on.path.length >= 2 && on.path.every(isPair)) || say("is a list of at least two [x, y] points"),
    flat: (on, { pieces, call, align }) => {
      const points = on.flip ? on.path.slice().reverse() : on.path;
      const curve = pathCurve(points, on.smooth ?? points.length > 2);
      const { lo, hi, width } = lineSpan(pieces);
      if (!on.fit && width > curve.length + 1e-6) throw new Error(`${call} is ${width.toFixed(1)} mm long, more than the path's ${curve.length.toFixed(1)} mm; a smaller size, a longer path, or fit: true`);
      const along = on.fit
        ? spread(pieces, curve.length, false)
        : (p: Piece) => (align === "left" ? p.s - lo : align === "right" ? curve.length - (hi - p.s) : curve.length / 2 + p.s - (lo + hi) / 2);
      return (p) => {
        const { p: q, dir } = curve.at(along(p));
        return { x: q[0] - p.v * Math.sin(dir), y: q[1] + p.v * Math.cos(dir), angle: dir };
      };
    },
  },

  cylinder: {
    keys: ["cylinder", "at", "pitch", "project"],
    check: (on, say) => {
      if (!positive(on.cylinder)) say("needs cylinder, the radius in mm above zero");
      if (on.pitch !== undefined && !(typeof on.pitch === "number" && Number.isFinite(on.pitch))) say("pitch is mm the line rises a turn");
    },
    solid: (on, { height, call }) => {
      const r = on.cylinder;
      const c = (on.pitch ?? 0) / (2 * Math.PI);
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const turned = s / Math.hypot(r, c);
          const theta = at + turned;
          const n: V3 = [Math.cos(theta), Math.sin(theta), 0];
          const t = unit3([-r * Math.sin(theta), r * Math.cos(theta), c]);
          return new Frame([r * n[0], r * n[1], v + c * turned], t, cross3(n, t), n);
        },
        radius: () => r,
        straightUp: true,
        shell: (lo, hi) => {
          if (!(r - height / 2 > 0)) throw new Error(`${call} is thicker than the cylinder's radius allows: height under ${2 * r} mm`);
          return { outer: cylinder(r + height / 2, hi - lo).at(0, 0, (lo + hi) / 2), inner: cylinder(r - height / 2, hi - lo + 2).at(0, 0, (lo + hi) / 2) };
        },
      };
    },
  },

  cone: {
    keys: ["cone", "at", "project"],
    check: (on, say) => {
      const c = on.cone;
      if (!(Array.isArray(c) && c.length === 3 && c.every((x) => typeof x === "number" && x >= 0 && Number.isFinite(x)) && c[2] > 0 && c[0] + c[1] > 0)) {
        say("is [r1, r2, h] as cone() takes them, the radii at z = -h/2 and +h/2");
      }
    },
    solid: (on, { height, call }) => {
      const [r1, r2, h] = on.cone;
      const slant = Math.hypot(h, r2 - r1);
      const rho = (z: number) => (r1 + r2) / 2 + ((r2 - r1) * z) / h;
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const z = (v * h) / slant;
          const theta = at + s / rho(z);
          const n = unit3([h * Math.cos(theta), h * Math.sin(theta), r1 - r2]);
          const t: V3 = [-Math.sin(theta), Math.cos(theta), 0];
          return new Frame([rho(z) * Math.cos(theta), rho(z) * Math.sin(theta), z], t, cross3(n, t), n);
        },
        radius: (f) => rho(f.origin[2]),
        straightUp: true,
        shell: (lo, hi) => {
          // A cone offset along its normal is a cone of the same slope, its radii moved by the offset over the cosine of that slope.
          const offset = ((height / 2) * slant) / h;
          if (!(Math.min(rho(lo - 1), rho(hi + 1)) - offset > 0)) throw new Error(`${call} reaches the cone's point: move it to the wider part, or a smaller size`);
          return {
            outer: cone(rho(lo) + offset, rho(hi) + offset, hi - lo).at(0, 0, (lo + hi) / 2),
            inner: cone(rho(lo - 1) - offset, rho(hi + 1) - offset, hi - lo + 2).at(0, 0, (lo + hi) / 2),
          };
        },
      };
    },
  },

  sphere: {
    keys: ["sphere", "at", "latitude", "project"],
    check: (on, say) => {
      if (!positive(on.sphere)) say("needs sphere, the radius in mm above zero");
      if (on.latitude !== undefined && !(typeof on.latitude === "number" && Math.abs(on.latitude) <= 90)) say("latitude is -90 to 90 degrees");
    },
    solid: (on, { height, call }) => {
      const r = on.sphere;
      const latitude = (on.latitude ?? 0) * DEG;
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const phi = latitude + v / r;
          // At a pole only the text's middle has a frame, the one a parallel projection takes.
          if (s !== 0 && !(Math.cos(phi) * r > 1e-6)) throw new Error(`${call} runs over the sphere's pole: a lower latitude, or project: "parallel" to lay it across the top`);
          const theta = s === 0 ? at : at + s / (r * Math.cos(phi));
          const n: V3 = [Math.cos(phi) * Math.cos(theta), Math.cos(phi) * Math.sin(theta), Math.sin(phi)];
          const t: V3 = [-Math.sin(theta), Math.cos(theta), 0];
          return new Frame([r * n[0], r * n[1], r * n[2]], t, cross3(n, t), n);
        },
        radius: () => r,
        shell: () => {
          if (!(r - height / 2 > 0)) throw new Error(`${call} is thicker than the sphere's radius allows: height under ${2 * r} mm`);
          return { outer: sphere(r + height / 2), inner: sphere(r - height / 2) };
        },
      };
    },
  },
};

const PLACEMENT_KINDS = Object.keys(PLACEMENTS) as PlacementKind[];

const cross3 = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit3 = (a: V3): V3 => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return [a[0] / l, a[1] / l, a[2] / l];
};

/** A shape turned so its X, Y and Z run along `t`, `u` and `n` (a right-handed frame of unit vectors). */
function orient(shape: Shape, t: V3, u: V3, n: V3): Shape {
  const m = [
    [t[0], u[0], n[0]],
    [t[1], u[1], n[1]],
    [t[2], u[2], n[2]],
  ];
  const angle = Math.acos(Math.min(1, Math.max(-1, (m[0][0] + m[1][1] + m[2][2] - 1) / 2)));
  if (angle < 1e-12) return shape;
  let axis: V3;
  if (Math.PI - angle > 1e-6) axis = [m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]];
  else {
    // A half turn: the axis is the column of (M + I) / 2 with the largest diagonal.
    const i = [0, 1, 2].reduce((best, k) => (m[k][k] > m[best][best] ? k : best), 0);
    axis = [0, 1, 2].map((k) => (m[k][i] + m[i][k]) / 2 + (k === i ? 1 : 0)) as V3;
  }
  const [x, y, z] = unit3(axis);
  return shape.rotate({ x, y, z }, (angle * 180) / Math.PI);
}

/** `on`'s spelling checked: one kind, its keys, then its own numbers. */
function checkPlacement(on: unknown, fn: string): TextPlacement {
  if (on instanceof Frame) return on;
  const named = list(PLACEMENT_KINDS.map((k) => `\`${k}\``));
  if (!isObject(on)) throw new Error(`${fn}'s on is an object naming one of ${named}: on: { cylinder: 20 }`);
  const kinds = PLACEMENT_KINDS.filter((k) => k in on);
  if (kinds.length !== 1) throw new Error(`${fn}'s on names one of ${named}; got ${kinds.length ? list(kinds) : "none"}`);
  const kind = kinds[0];
  const placement = PLACEMENTS[kind] as Placement<Record<string, unknown>>;
  const o = on as Record<string, unknown>;
  const say = (rule: string): never => {
    throw new Error(`${fn}'s on: { ${kind} } ${rule}; got ${describeArgument(Object.fromEntries(placement.keys.filter((k) => k in o).map((k) => [k, o[k]])))}`);
  };
  const unknown = unknownKeys(o, placement.keys, (key) => (key === "radius" ? kind : key === "angle" ? "at" : undefined));
  if (unknown) throw new Error(`${fn}'s on: { ${kind} } ${unknown}; it takes ${list(placement.keys.map((k) => `\`${k}\``))}`);
  if (o.at !== undefined && !(typeof o.at === "number" && Number.isFinite(o.at))) say("at is degrees from +X anticlockwise");
  if (o.project !== undefined && o.project !== "radial" && o.project !== "parallel") say('project is "radial" or "parallel"');
  placement.check(o, say);
  return on as TextPlacement;
}

/** A curve in XY by arc length: its point and direction `s` mm along. */
type Curve2 = { length: number; at: (s: number) => { p: [number, number]; dir: number } };

/** A natural cubic spline through the points, by chord length; or the polyline. Sampled to arc length. */
function pathCurve(points: [number, number][], smooth: boolean): Curve2 {
  const n = points.length;
  const knots = [0];
  for (let i = 1; i < n; i++) knots.push(knots[i - 1] + Math.hypot(points[i][0] - points[i - 1][0], points[i][1] - points[i - 1][1]));
  if (knots.some((k, i) => i > 0 && k === knots[i - 1])) throw new Error("text's on: { path } repeats a point; give each point once");
  // Second derivatives of the natural cubic through each coordinate (zero at both ends).
  const second = (axis: 0 | 1) => {
    const m = new Array(n).fill(0);
    if (!smooth || n < 3) return m;
    const a: number[] = [];
    const b: number[] = [];
    const c: number[] = [];
    const d: number[] = [];
    for (let i = 1; i < n - 1; i++) {
      const h0 = knots[i] - knots[i - 1];
      const h1 = knots[i + 1] - knots[i];
      a.push(h0);
      b.push(2 * (h0 + h1));
      c.push(h1);
      d.push(6 * ((points[i + 1][axis] - points[i][axis]) / h1 - (points[i][axis] - points[i - 1][axis]) / h0));
    }
    for (let i = 1; i < b.length; i++) {
      const w = a[i] / b[i - 1];
      b[i] -= w * c[i - 1];
      d[i] -= w * d[i - 1];
    }
    for (let i = b.length - 1; i >= 0; i--) m[i + 1] = (d[i] - (i + 1 < b.length ? c[i] * m[i + 2] : 0)) / b[i];
    return m;
  };
  const mx = second(0);
  const my = second(1);
  const evaluate = (t: number): { p: [number, number]; d: [number, number] } => {
    let i = 0;
    while (i < n - 2 && t > knots[i + 1]) i++;
    const h = knots[i + 1] - knots[i];
    const A = (knots[i + 1] - t) / h;
    const B = (t - knots[i]) / h;
    const coord = (axis: 0 | 1, m: number[]) => {
      const y0 = points[i][axis];
      const y1 = points[i + 1][axis];
      const value = A * y0 + B * y1 + ((A * A * A - A) * m[i] + (B * B * B - B) * m[i + 1]) * (h * h) / 6;
      const slope = (y1 - y0) / h + ((-(3 * A * A - 1) * m[i] + (3 * B * B - 1) * m[i + 1]) * h) / 6;
      return [value, slope];
    };
    const [x, dx] = coord(0, mx);
    const [y, dy] = coord(1, my);
    return { p: [x, y], d: [dx, dy] };
  };
  const samples: { t: number; s: number }[] = [{ t: 0, s: 0 }];
  const steps = 64 * (n - 1);
  let previous = evaluate(0).p;
  for (let k = 1; k <= steps; k++) {
    const t = (knots[n - 1] * k) / steps;
    const p = evaluate(t).p;
    samples.push({ t, s: samples[k - 1].s + Math.hypot(p[0] - previous[0], p[1] - previous[1]) });
    previous = p;
  }
  const length = samples[samples.length - 1].s;
  return {
    length,
    at: (s: number) => {
      let k = 1;
      while (k < samples.length - 1 && samples[k].s < s) k++;
      const a = samples[k - 1];
      const b = samples[k];
      const t = a.t + ((s - a.s) / (b.s - a.s || 1)) * (b.t - a.t);
      const e = evaluate(Math.min(knots[n - 1], Math.max(0, t)));
      return { p: e.p, dir: Math.atan2(e.d[1], e.d[0]) };
    },
  };
}

/** Pieces laid out flat along X, or by `on`: each extruded `height` thick, along the surface normal on a solid. */
function placePieces(pieces: Piece[], on: TextPlacement | undefined, height: number, call: string, align: "left" | "center" | "right"): Shape {
  const layout: Layout = { pieces, height, call, align };
  const joined = (solids: Shape[]) => (solids.length === 1 ? solids[0] : union(...solids));
  // Each piece drawn in its own frame and moved there, so the same letter is the same subtree wherever it stands, which the kernel builds once.
  const flat = (spot: (piece: Piece) => Spot) =>
    joined(
      pieces.map((piece) => {
        const { x, y, angle } = spot(piece);
        const drawn = outlineSolid(piece.contours((px, py) => [px, py]), height, call);
        return (angle ? drawn.rotate("z", (angle * 180) / Math.PI) : drawn).at(x, y, 0);
      }),
    );
  if (!on) return flat((piece) => ({ x: piece.s, y: piece.v, angle: 0 }));
  if (on instanceof Frame) return flat((piece) => ({ x: piece.s, y: piece.v, angle: 0 })).in(on);
  const kind = PLACEMENT_KINDS.find((k) => k in on)!;
  const placement = PLACEMENTS[kind] as Placement<TextPlacement>;
  if ("flat" in placement) return flat(placement.flat(on, layout));
  return wrap(placement.solid(on, layout), (on as { project?: string }).project === "parallel", layout);
}

/**
 * Pieces on a surface: each a prism along the normal at its frame, deep enough
 * to meet the surface across its whole width, all clipped to the shell. Parallel
 * projection gives every piece the frame at the text's middle, moved along it.
 */
function wrap(surface: Surface, parallel: boolean, { pieces, height, call }: Layout): Shape {
  const middle = surface.frame(0, 0);
  const solids: Shape[] = [];
  let lo = Infinity;
  let hi = -Infinity;
  for (const piece of pieces) {
    const f = parallel ? middle.at(piece.s, piece.v) : surface.frame(piece.s, piece.v);
    // How far the piece reaches from where the surface is touched: itself, or its whole offset from the middle.
    const across = surface.straightUp ? 0 : 1;
    const reach = parallel
      ? Math.hypot(Math.abs(piece.s) + piece.halfWidth, across * (Math.abs(piece.v) + piece.halfHeight))
      : Math.hypot(piece.halfWidth, across * piece.halfHeight);
    const r = surface.radius(parallel ? middle : f);
    if (!(reach < r * 0.95)) {
      throw new Error(
        parallel
          ? `${call} is too wide to project onto this surface from one direction: project: "radial" wraps it, or a smaller size`
          : `${call}: a letter is wider than the surface bends to take; a smaller size, or a larger solid`,
      );
    }
    const sag = r - Math.sqrt(r * r - reach * reach);
    const length = height + 2 * (sag + 0.5);
    solids.push(outlineSolid(piece.contours((x, y) => [x, y]), length, call).in(f));
    const z = Math.abs(f.y[2]) * piece.halfHeight + Math.abs(f.x[2]) * piece.halfWidth + Math.abs(f.z[2]) * (length / 2);
    lo = Math.min(lo, f.origin[2] - z - 0.5);
    hi = Math.max(hi, f.origin[2] + z + 0.5);
  }
  const { outer, inner } = surface.shell(lo, hi);
  return (solids.length === 1 ? solids[0] : union(...solids)).intersect(outer).cut(inner);
}

/**
 * Letters as a solid, flat in XY reading along +X; `.cut()` it to engrave,
 * `.union()` it to raise.
 *
 * - `size` is a capital's height in mm, `height` the thickness along Z;
 *   centred on the letters in X, the capitals in Y.
 * - Engrave `d` deep into a face at `z = t`: height `2 * d`, placed at `t`.
 *   Raise `r` proud: height `r`, placed at `t + r / 2`.
 * - `font`: a .ttf or .otf in the part's folder, or Overpass; `\n` starts a
 *   line; a missing glyph is refused by name.
 * - Strokes under `minStroke` (0.3 mm) are refused with the size that holds
 *   them; lower it for resin or laser.
 * - `on` lays it along a curve or round a solid (`TextPlacement`); cut right
 *   through, `stencil: true` keeps the middles of O, A and B.
 *
 * @example
 *     const plate = box(50, 24, 3).at(0, 0, 1.5);
 *     // engraved 0.6 deep in the top face (z = 3): 1.2 thick, centred on it
 *     const engraved = text("PWR", 6, 1.2).at(0, 5, 3);
 *     // raised 0.8 proud: 0.8 thick, standing on the face
 *     const raised = text("12 V", 5, 0.8).at(0, -6, 3 + 0.8 / 2);
 *     return plate.cut(engraved).union(raised);
 *
 * @remarks
 * Outlines are the font's own quadratic curves, built exactly: a smooth run
 * of them is one quadratic B-spline (a run's joins lie exactly in line with
 * their controls), which is what makes a word a few hundred milliseconds
 * rather than seconds. A counter (the hole in `o`) is cut from its letter.
 * The built-in font is read once at build time into `glyphs.ts`
 * (app/fonts/README.md). A part's own font is read by the host, in Rust
 * (crates/parcad-font), into a table of the same shape, cached by the file's
 * bytes; a CFF font's cubic outlines are built as cubic Béziers. Spacing is the
 * font's advances and kerning; each glyph's thinnest stroke is measured into
 * the table (the smallest disk touching both sides of a stroke, away from
 * corners). Outlines that cross each other — a variable font's, usually — are
 * refused: nesting is what tells a counter from a letter. Raised letters stand
 * on the face rather than sink into it: a sunk base is buried faces the
 * union has to check, twice the build.
 */
export function text(content: string, size: number, height: number, options: TextOptions = {}): Shape {
  const call = `text(${[content, size, height].map(describeArgument).join(", ")})`;
  if (typeof content === "number") content = String(content);
  if (typeof content !== "string") {
    throw new Error(`text takes the words as a string first, then a cap height and a thickness in mm: text("PWR", 4, 1). Got ${call}.`);
  }
  requireSizes("text", 'text takes a string, then a cap height and a thickness in mm, both above zero: text("PWR", 4, 1)', [size, height], "above zero");
  if (!isObject(options)) throw new Error(`text's fourth argument is an options object, { align, letterSpacing, lineHeight, minStroke, on, stencil }`);
  const unknown = unknownKeys(options as Record<string, unknown>, TEXT_KEYS, (key) =>
    (TEXT_SYNONYMS as Record<string, string | undefined>)[key],
  );
  if (unknown) throw new Error(`text's options ${unknown}; it takes ${list(TEXT_KEYS.map((k) => `\`${k}\``))}`);
  const align = options.align ?? "center";
  if (!["left", "center", "right"].includes(align as string)) throw new Error(`text align is "left", "center" or "right"; got ${describeArgument(align)}`);
  const face = options.font === undefined ? builtInTypeface() : ownTypeface(options.font, content);
  const scale = size / face.font.capHeight;
  const letterSpacing = options.letterSpacing ?? 0;
  if (typeof letterSpacing !== "number" || !Number.isFinite(letterSpacing)) throw new Error(`text letterSpacing is mm added after each letter; got ${describeArgument(letterSpacing)}`);
  const naturalLine = (face.font.ascender - face.font.descender + face.font.lineGap) * scale;
  const lineHeight = options.lineHeight ?? Number(naturalLine.toFixed(3));
  if (!(typeof lineHeight === "number" && lineHeight >= size)) {
    throw new Error(`text lineHeight is mm from one baseline to the next, at least the size (${size}); got ${describeArgument(lineHeight)}. The font's own is ${naturalLine.toFixed(2)} mm at size ${size}`);
  }
  const stencil = options.stencil ?? false;
  if (!(stencil === false || stencil === true || (typeof stencil === "number" && stencil > 0 && stencil < size))) {
    throw new Error(`text stencil is true, or the bridges' width in mm under the size; got ${describeArgument(stencil)}`);
  }
  const bridge = stencil === true ? Math.max(0.8, 0.12 * size) : stencil === false ? 0 : stencil;
  const minStroke = options.minStroke ?? MIN_STROKE_MM;
  if (!(typeof minStroke === "number" && minStroke >= 0)) throw new Error(`text minStroke is mm, zero or more; got ${describeArgument(minStroke)}`);

  // Lay out every line in font units, baseline at y = 0, the line's first pen position at x = 0.
  type Placed = { glyph: Glyph; x: number; y: number; ch: string };
  const lines: { placed: Placed[]; min: number; max: number }[] = [];
  const missing = new Set<string>();
  content.split("\n").forEach((line, row) => {
    const placed: Placed[] = [];
    let pen = 0;
    let previous: string | undefined;
    let min = Infinity;
    let max = -Infinity;
    for (const ch of line) {
      const glyph = face.glyph(ch);
      if (!glyph) {
        missing.add(ch);
        continue;
      }
      if (previous !== undefined) pen += face.kerning(previous, ch);
      if (glyph.contours.length) {
        placed.push({ glyph, x: pen, y: -row * (lineHeight / scale), ch });
        min = Math.min(min, pen + glyph.xMin);
        max = Math.max(max, pen + glyph.xMax);
      }
      pen += glyph.advance + letterSpacing / scale;
      previous = ch;
    }
    lines.push({ placed, min, max });
  });
  const named = (chars: Iterable<string>) => list([...chars].map((ch) => `${JSON.stringify(ch)} (U+${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")})`));
  if (missing.size) {
    throw new Error(
      face.file === undefined
        ? `text has no glyph for ${named(missing)}; its built-in font draws Latin, Cyrillic, digits and ${GLYPH_SIGNS}, and font: "MyFont.ttf" lays out a font file in the part's folder. Got ${call}.`
        : `text has no glyph for ${named(missing)} in ${face.file}; leave them out, or use a font that draws them. Got ${call}.`,
    );
  }
  const crossing = [...new Set(lines.flatMap((line) => line.placed.map((p) => p.ch)))].filter((ch) => face.overlapping.has(ch));
  if (crossing.length) {
    throw new Error(
      `text's font ${face.file} draws ${named(crossing)} with outlines that cross each other, which no solid is built from; ` +
        `remove the overlaps (python3 -m fontTools.ttLib.removeOverlaps ${face.file} Flat.ttf, which needs skia-pathops) or use a static, non-variable cut of the font. Got ${call}.`,
    );
  }
  const inked = lines.filter((line) => line.placed.length);
  if (!inked.length) throw new Error(`text needs at least one visible character; got ${call}`);

  const thinnest = Math.min(...inked.flatMap((line) => line.placed.map((p) => p.glyph.stroke))) * scale;
  if (thinnest < minStroke) {
    const worst = inked.flatMap((line) => line.placed).reduce((a, b) => (b.glyph.stroke < a.glyph.stroke ? b : a));
    const holds = Math.ceil(((minStroke / thinnest) * size) * 10) / 10;
    throw new Error(
      `text strokes are ${thinnest.toFixed(2)} mm at size ${size} (thinnest in ${JSON.stringify(worst.ch)}), under minStroke ${minStroke} mm` +
        `${options.minStroke === undefined ? ", the thinnest a 0.4 mm nozzle prints" : ""}. Size ${holds} holds it` +
        `${options.minStroke === undefined ? ", or pass { minStroke: 0.2 } for a finer process (resin, laser)" : ""}.`,
    );
  }

  const widest = Math.max(...inked.map((line) => line.max - line.min));
  const anchorX = align === "left" ? 0 : align === "right" ? widest : widest / 2;
  const lastBaseline = -(lines.length - 1) * (lineHeight / scale);
  const middleY = (face.font.capHeight + lastBaseline) / 2;
  const capMiddle = face.font.capHeight / 2;
  const pieces: Piece[] = [];
  for (const line of inked) {
    const lineWidth = line.max - line.min;
    const lead = align === "left" ? 0 : align === "right" ? widest - lineWidth : (widest - lineWidth) / 2;
    for (const p of line.placed) {
      // Each letter in a frame of its own: its ink's middle across, the capitals' middle up.
      const middle = (p.glyph.xMin + p.glyph.xMax) / 2;
      const glyph = p.glyph;
      pieces.push({
        contours: (at) => {
          const local = (x: number, y: number) => at((x - middle) * scale, (y - capMiddle) * scale);
          const drawn = glyph.contours.map((c) => ({ entries: glyphSection(c.points, local), depth: c.depth, solid: c.depth % 2 === 0 }));
          if (!bridge) return drawn;
          // A stencil keeps a strip of the material across each counter, top to bottom of the letter, so a cut through leaves the counter held.
          const half = bridge / 2 / scale;
          const strips = glyph.contours
            .filter((c) => c.depth === 1)
            .map((c) => {
              const xs = c.points.map((q) => q.x);
              const x = (Math.min(...xs) + Math.max(...xs)) / 2;
              const [y0, y1] = [glyph.yMin - 20, glyph.yMax + 20];
              return { entries: [local(x - half, y0), local(x + half, y0), local(x + half, y1), local(x - half, y1)], depth: 1, solid: false };
            });
          return [...drawn, ...strips];
        },
        s: (p.x + middle - line.min + lead - anchorX) * scale,
        v: (p.y + capMiddle - middleY) * scale,
        halfWidth: ((glyph.xMax - glyph.xMin) / 2) * scale,
        halfHeight: Math.max(glyph.yMax - capMiddle, capMiddle - glyph.yMin) * scale,
      });
    }
  }
  return placePieces(pieces, options.on === undefined ? undefined : checkPlacement(options.on, "text"), height, call, align as "left" | "center" | "right");
}

/** How `text` lays its letters out; every length is in mm. */
export interface TextOptions {
  /** Where x = 0 is, and how lines line up: `"center"` (the default), `"left"` or `"right"`. */
  align?: "left" | "center" | "right";
  /** Added after every letter, on top of the font's own spacing; negative closes letters up. */
  letterSpacing?: number;
  /** From one baseline to the next; the font's own by default, 1.66 × size for Overpass. */
  lineHeight?: number;
  /** The thinnest stroke allowed, 0.3 by default; lower it for resin or a laser. */
  minStroke?: number;
  /** Along a circle, a spiral or a curve, or wrapped round a cylinder, cone or sphere: see `TextPlacement`. */
  on?: TextPlacement;
  /** Bridges across every counter, so letters cut right through keep the middles of O, A and B: `true` (0.8 mm or 0.12 × size), or a width in mm. */
  stencil?: boolean | number;
  /** A .ttf or .otf file in the part's own folder, laid out instead of Overpass: `"Label.ttf"`, or `"fonts/Label.otf"` below it. */
  font?: string;
}

const TEXT_KEYS = ["align", "letterSpacing", "lineHeight", "minStroke", "on", "stencil", "font"];
const TEXT_SYNONYMS = { typeface: "font", fontFamily: "font", fontFile: "font", spacing: "letterSpacing", tracking: "letterSpacing", lineSpacing: "lineHeight", leading: "lineHeight", halign: "align", path: "on: { path }", wrap: "on", around: "on" };
/** The thinnest stroke `text` builds unasked: the print check's floor, below which a 0.4 mm nozzle lays nothing. */
const MIN_STROKE_MM = 0.3;
const GLYPH_SIGNS = "° ± × ÷ µ Ω ← → ↑ ↓ € № and common punctuation";

/** A point of a glyph's contour: on the curve, or a control of a quadratic or of a cubic (two in a row). */
type GlyphPoint = { x: number; y: number; on: boolean; cubic?: boolean };
type Glyph = { advance: number; stroke: number; xMin: number; xMax: number; yMin: number; yMax: number; contours: { depth: number; points: GlyphPoint[] }[] };

/** A font's table, decoded a glyph at a time as text asks for it. */
class Typeface {
  readonly font: FontTable["font"];
  readonly overlapping: Set<string>;
  /** Every character this table was read for, the missing ones included. */
  readonly asked: Set<string>;
  private lines: Map<string, string> | undefined;
  private readonly decoded = new Map<string, Glyph | undefined>();
  private pairs: Map<string, number> | undefined;

  /** `file` is the part's own font the table was read from; the built-in one has none. */
  constructor(
    private readonly table: FontTable,
    readonly file?: string,
  ) {
    this.font = table.font;
    this.overlapping = new Set(table.overlapping ?? "");
    this.asked = new Set([...table.glyphs.map((line) => String.fromCodePoint(line.codePointAt(0)!)), ...table.missing]);
  }

  glyph(ch: string): Glyph | undefined {
    if (this.decoded.has(ch)) return this.decoded.get(ch);
    if (!this.lines) {
      this.lines = new Map();
      for (const line of this.table.glyphs) {
        const first = String.fromCodePoint(line.codePointAt(0)!);
        this.lines.set(first, line.slice(first.length));
      }
    }
    const encoded = this.lines.get(ch);
    const glyph = encoded === undefined ? undefined : decodeGlyph(encoded);
    this.decoded.set(ch, glyph);
    return glyph;
  }

  kerning(left: string, right: string): number {
    if (!this.pairs) {
      this.pairs = new Map();
      const { left: lefts, right: rights, pairs } = this.table.kerning;
      for (const pair of pairs ? pairs.split(",") : []) {
        const [l, r, value] = pair.split(" ").map(Number);
        for (const a of lefts[l]) for (const b of rights[r]) this.pairs.set(a + b, value);
      }
    }
    return this.pairs.get(left + right) ?? 0;
  }
}

let builtIn: Typeface | undefined;
function builtInTypeface(): Typeface {
  return (builtIn ??= new Typeface({ font: FONT, missing: MISSING, glyphs: GLYPHS, kerning: KERNING }));
}

/** The part's own font `file`, read for every character of `content` and those asked of it before. */
function ownTypeface(file: unknown, content: string): Typeface {
  if (typeof file !== "string" || !file.trim()) {
    throw new Error(`text's font is the name of a .ttf or .otf file in the part's folder, like font: "Label.ttf"; got ${describeArgument(file)}`);
  }
  if (!fontReader) throw new Error("text's font can only be read where parts are saved; build the part in parcad, with the font in its folder");
  const part = importing.length ? importing[importing.length - 1].name : undefined;
  const key = `${part ?? ""}\n${file}`;
  const known = typefaces.get(key);
  const wanted = [...new Set(content.replace(/\n/g, ""))];
  if (known && wanted.every((ch) => known.asked.has(ch))) return known;
  // Asked again with every character so far, so kerning between old and new ones is in the table.
  const characters = [...new Set([...(known?.asked ?? []), ...wanted])].join("");
  const face = new Typeface(fontReader(file, characters, part), file);
  typefaces.set(key, face);
  return face;
}

/** One glyph's line of the table, after its character: "advance stroke|depth:contour|…". */
function decodeGlyph(encoded: string): Glyph {
  const [head, ...contourText] = encoded.split("|");
  const [advance, stroke] = head.split(" ").map(Number);
  let xMin = Infinity;
  let xMax = -Infinity;
  let yMin = Infinity;
  let yMax = -Infinity;
  const contours = contourText.map((text) => {
    const colon = text.indexOf(":");
    const points = text
      .slice(colon + 1)
      .split(" ")
      .map((token): GlyphPoint => {
        const mark = token[0];
        const on = mark !== "~" && mark !== "^";
        const [x, y] = (on ? token : token.slice(1)).split(",").map(Number);
        return mark === "^" ? { x, y, on, cubic: true } : { x, y, on };
      });
    const n = points.length;
    points.forEach((p, i) => {
      // Controls bound the curve, which is all the height is used for: how deep to project.
      yMin = Math.min(yMin, p.y);
      yMax = Math.max(yMax, p.y);
      if (p.on) {
        xMin = Math.min(xMin, p.x);
        xMax = Math.max(xMax, p.x);
        return;
      }
      // A curve's own extremes in x, where it bulges past its ends: once per segment, at its first control.
      const a = points[(i - 1 + n) % n];
      if (!a.on) return;
      const poles = p.cubic ? [a.x, p.x, points[(i + 1) % n].x, points[(i + 2) % n].x] : [a.x, p.x, points[(i + 1) % n].x];
      for (const t of bulges(poles)) {
        const x = bernstein(poles, t);
        xMin = Math.min(xMin, x);
        xMax = Math.max(xMax, x);
      }
    });
    return { depth: Number(text.slice(0, colon)), points };
  });
  return { advance, stroke, xMin, xMax, yMin, yMax, contours };
}

/** A Bézier's value at `t`, from its poles along one axis. */
function bernstein(poles: number[], t: number): number {
  let row = poles;
  while (row.length > 1) row = row.slice(1).map((b, i) => row[i] + t * (b - row[i]));
  return row[0];
}

/** Where, strictly inside, a quadratic's or cubic's derivative along one axis vanishes. */
function bulges(poles: number[]): number[] {
  const inside = (t: number) => t > 0 && t < 1;
  if (poles.length === 3) {
    const [a, b, c] = poles;
    const denominator = a - 2 * b + c;
    return denominator === 0 ? [] : [(a - b) / denominator].filter(inside);
  }
  const [a, b, c, d] = poles;
  // The derivative over 3, (b − a)(1 − t)² + 2(c − b)(1 − t)t + (d − c)t², as qa t² + qb t + qc.
  const qa = -a + 3 * b - 3 * c + d;
  const qb = 2 * (a - 2 * b + c);
  const qc = b - a;
  if (Math.abs(qa) < 1e-12) return Math.abs(qb) < 1e-12 ? [] : [-qc / qb].filter(inside);
  const disc = qb * qb - 4 * qa * qc;
  if (disc < 0) return [];
  return [(-qb + Math.sqrt(disc)) / (2 * qa), (-qb - Math.sqrt(disc)) / (2 * qa)].filter(inside);
}

function glyphSection(points: GlyphPoint[], at: (x: number, y: number) => [number, number]): SectionEntry[] {
  // The table's contours start on-curve; anticlockwise is what a section takes.
  let area = 0;
  points.forEach((p, i) => {
    const q = points[(i + 1) % points.length];
    area += p.x * q.y - q.x * p.y;
  });
  const ordered = area >= 0 ? points : [points[0], ...points.slice(1).reverse()];
  // Each stretch from one on-curve point to the next: straight, a quadratic with its control, or a cubic with its two.
  type Stretch = { from: GlyphPoint; control?: GlyphPoint; cubic?: [GlyphPoint, GlyphPoint] };
  const stretches: Stretch[] = [];
  const n = ordered.length;
  for (let i = 0; i < n; i++) {
    const p = ordered[i];
    if (!p.on) continue;
    const next = ordered[(i + 1) % n];
    const controls = next.on ? [] : next.cubic ? [next, ordered[(i + 2) % n]] : [next];
    const end = ordered[(i + 1 + controls.length) % n];
    if (end.x === p.x && end.y === p.y) continue;
    // A control on the chord is a straight edge; the kernel would build a flat B-spline face.
    const chord = Math.hypot(end.x - p.x, end.y - p.y);
    const off = Math.max(0, ...controls.map((c) => Math.abs((end.x - p.x) * (c.y - p.y) - (end.y - p.y) * (c.x - p.x)) / chord));
    if (!(off > 0.01)) stretches.push({ from: p });
    else if (controls.length === 2) stretches.push({ from: p, cubic: [controls[0], controls[1]] });
    else stretches.push({ from: p, control: next });
  }
  const m = stretches.length;
  const ahead = (a: GlyphPoint, b: GlyphPoint, c: GlyphPoint) =>
    (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) === 0 && (b.x - a.x) * (c.x - b.x) + (b.y - a.y) * (c.y - b.y) > 0;
  // Where stretch i begins, does the outline run straight on (no corner to draw)?
  // Two quadratics whose controls lie exactly in line through the point are one
  // curve there, which a single quadratic B-spline draws exactly; two collinear
  // lines are one line.
  // A cubic is always an entry of its own.
  const straight = (s: Stretch) => !s.control && !s.cubic;
  const through = (i: number) => {
    const before = stretches[(i - 1 + m) % m];
    const after = stretches[i];
    const p = after.from;
    if (before.control && after.control) return ahead(before.control, p, after.control);
    if (straight(before) && straight(after)) return ahead(before.from, p, stretches[(i + 1) % m].from);
    return false;
  };
  let first = 0;
  while (first < m && through(first)) first++;
  if (first === m) first = 0;
  const entries: SectionEntry[] = [];
  for (let k = 0; k < m; ) {
    const i = (first + k) % m;
    entries.push(at(stretches[i].from.x, stretches[i].from.y));
    const cubic = stretches[i].cubic;
    if (cubic) {
      entries.push({ bezier: cubic.map((c) => at(c.x, c.y)) });
      k++;
      continue;
    }
    if (!stretches[i].control) {
      k++;
      while (k < m && straight(stretches[(first + k) % m]) && through((first + k) % m)) k++;
      continue;
    }
    const run = [stretches[i]];
    k++;
    while (k < m && stretches[(first + k) % m].control && through((first + k) % m)) run.push(stretches[(first + k++) % m]);
    if (run.length === 1) {
      entries.push({ bezier: [at(run[0].control!.x, run[0].control!.y)] });
      continue;
    }
    // Knot spans in the ratio each joining point divides its two controls, so the B-spline passes through it.
    const knots = [0, 0, 0];
    let span = 1;
    let u = 0;
    for (let j = 1; j < run.length; j++) {
      u += span;
      knots.push(u);
      const p = run[j].from;
      const c0 = run[j - 1].control!;
      const c1 = run[j].control!;
      span *= Math.hypot(c1.x - p.x, c1.y - p.y) / Math.hypot(p.x - c0.x, p.y - c0.y);
    }
    u += span;
    knots.push(u, u, u);
    entries.push({ bspline: run.map((s) => at(s.control!.x, s.control!.y)), degree: 2, knots: knots.map((t) => t / u) });
  }
  return entries;
}

/**
 * An SVG path as a solid, for an icon, a logo or an outline drawn elsewhere:
 * flat in XY as a viewer shows it from above, centred on its outline and on
 * its thickness; `.cut()` or `.union()` it like `text`.
 *
 * - `d` is a `<path>`'s `d`, or a list of them; a whole `<svg>` file is refused.
 * - One SVG unit is `scale` mm (1 by default), or `width` sets the width in mm.
 * - `viewBox: [x, y, w, h]` centres it on the drawing's viewBox instead, and
 *   `width` is then the viewBox's: paths given the same `viewBox` and `width`
 *   line up as drawn.
 * - `height` is the full thickness along Z.
 * - Filled by `fillRule`, `"nonzero"` (SVG's default) or `"evenodd"`;
 *   subpaths may nest but not cross.
 *
 * @example
 *     // a 24-unit heart icon, 20 mm wide, raised 1 mm on a 3 mm plate, with a dot of a second colour on it
 *     const drawing = { viewBox: [0, 0, 24, 24], width: 20 };
 *     const heart = svgPath("M12 21 L3.5 12.5 A5 5 0 0 1 12 6 A5 5 0 0 1 20.5 12.5 Z", 1, drawing);
 *     const dot = svgPath("M10 11 A2 2 0 1 0 14 11 A2 2 0 1 0 10 11 Z", 1, drawing);
 *     return { plate: box(30, 30, 3).at(0, 0, 1.5).union(heart.at(0, 0, 3.5)), dot: dot.at(0, 0, 4.5) };
 *
 * @remarks
 * A whole `<svg>` file is refused because its transforms and other elements
 * are not read. Lines, quadratic and cubic Béziers are built exactly as
 * section entries; a circular arc is an exact arc, and an elliptical one a `curve` entry
 * certified within 0.001 mm. A stroke's width is not read: only the filled
 * outline is built, so a line icon must be converted to outlines first
 * (Inkscape: Path › Stroke to Path).
 */
export function svgPath(d: string | string[], height: number, options: SvgOptions = {}): Shape {
  const paths = typeof d === "string" ? [d] : d;
  const call = `svgPath(${describeArgument(typeof d === "string" && d.length > 40 ? `${d.slice(0, 40)}…` : d)}, ${describeArgument(height)})`;
  if (!Array.isArray(paths) || !paths.length || paths.some((p) => typeof p !== "string")) {
    throw new Error(`svgPath takes a path's d attribute as a string, or a list of them, then a thickness in mm: svgPath("M0 0 L10 0 L5 8 Z", 2). Got ${call}.`);
  }
  if (paths.some((p) => p.includes("<"))) {
    throw new Error(`svgPath takes the d attribute of each <path>, not the SVG file: copy what is inside d="…". Transforms, <circle> and <rect> are not read; Inkscape's Path › Object to Path makes everything a path.`);
  }
  requireSizes("svgPath", 'svgPath takes a path d string, then a thickness in mm above zero: svgPath("M0 0 L10 0 L5 8 Z", 2)', [height], "above zero");
  if (!isObject(options)) throw new Error("svgPath's third argument is an options object, { scale, width, viewBox, fillRule, on }");
  const unknown = unknownKeys(options as Record<string, unknown>, SVG_KEYS, (key) => (key === "size" ? "width" : undefined));
  if (unknown) throw new Error(`svgPath's options ${unknown}; it takes ${list(SVG_KEYS.map((k) => `\`${k}\``))}`);
  const fillRule = options.fillRule ?? "nonzero";
  if (fillRule !== "nonzero" && fillRule !== "evenodd") throw new Error(`svgPath fillRule is "nonzero" or "evenodd"; got ${describeArgument(fillRule)}`);
  if (options.scale !== undefined && options.width !== undefined) throw new Error("svgPath takes scale or width, not both: width sets the scale");
  if (options.viewBox !== undefined && options.on !== undefined) {
    throw new Error("svgPath takes viewBox or on, not both: viewBox places a path where the drawing has it, on places it along a curve or surface. Drop viewBox and give the one path its own width");
  }

  const subpaths = paths.flatMap((p) => parseSvgPath(p));
  if (!subpaths.length) throw new Error(`svgPath found no closed outline in ${call}; a path starts with M`);
  const box = options.viewBox === undefined ? svgBounds(subpaths) : viewBoxBounds(options.viewBox);
  const drawnWidth = box.maxX - box.minX;
  let scale = options.scale ?? 1;
  if (options.width !== undefined) {
    if (!(typeof options.width === "number" && options.width > 0)) throw new Error(`svgPath width is mm, above zero; got ${describeArgument(options.width)}`);
    if (!(drawnWidth > 0)) throw new Error("svgPath cannot set the width of an outline with no width");
    scale = options.width / drawnWidth;
  }
  if (!(typeof scale === "number" && scale > 0 && Number.isFinite(scale))) throw new Error(`svgPath scale is mm per SVG unit, above zero; got ${describeArgument(scale)}`);
  const cx = (box.minX + box.maxX) / 2;
  const cy = (box.minY + box.maxY) / 2;
  const polys = subpaths.map(svgFlatten);
  svgCrossings(polys);
  const fills = svgFills(polys, fillRule);
  const piece: Piece = {
    // SVG's y points down the page; flipped, the outline reads as drawn when seen from +Z.
    contours: (at) =>
      subpaths.flatMap((segments, i) => {
        const { depth, solid } = fills[i];
        return solid === undefined ? [] : [{ depth, solid, entries: svgSection(segments, polys[i], (x, y) => at((x - cx) * scale, (cy - y) * scale)) }];
      }),
    s: 0,
    v: 0,
    halfWidth: (drawnWidth * scale) / 2,
    halfHeight: ((box.maxY - box.minY) * scale) / 2,
  };
  if (fills.every((f) => !f.solid)) throw new Error(`${call} fills nothing: every outline is a hole`);
  return placePieces([piece], options.on === undefined ? undefined : checkPlacement(options.on, "svgPath"), height, call, "center");
}

/** A `viewBox` as the box `svgPath` centres on, refused unless it is four numbers with a width and height above zero. */
function viewBoxBounds(viewBox: unknown): { minX: number; maxX: number; minY: number; maxY: number } {
  const numbers = Array.isArray(viewBox) && viewBox.length === 4 && viewBox.every((n) => typeof n === "number" && Number.isFinite(n));
  if (!numbers || !(viewBox[2] > 0 && viewBox[3] > 0)) {
    throw new Error(`svgPath viewBox is [x, y, width, height] in SVG units, as the <svg> tag writes it, width and height above zero: { viewBox: [0, 0, 600, 900] }; got ${describeArgument(viewBox)}`);
  }
  const [x, y, w, h] = viewBox as number[];
  return { minX: x, maxX: x + w, minY: y, maxY: y + h };
}

/** How deep each subpath nests and whether it is material, by the fill rule; `solid` undefined draws no edge at all. */
function svgFills(polys: SvgPoint[][], fillRule: "nonzero" | "evenodd"): { depth: number; solid: boolean | undefined }[] {
  return polys.map((poly, i) => {
    const depth = polys.filter((other, j) => j !== i && pointInPolygon(poly[0], other)).length;
    if (fillRule === "evenodd") return { depth, solid: depth % 2 === 0 };
    const outside = polys.reduce((w, other, j) => (j !== i && pointInPolygon(poly[0], other) ? w + Math.sign(polygonArea(other)) : w), 0);
    const inside = outside + Math.sign(polygonArea(poly));
    // A contour with fill on both sides, or neither, draws no edge at all.
    return { depth, solid: (outside === 0) !== (inside === 0) ? inside !== 0 : undefined };
  });
}

/**
 * A whole SVG drawing as one solid per colour, each where it shows: a
 * logo, an icon or traced art in several colours, for `printedTogether`.
 * Returns `{ "#rrggbb": Shape }`, each wearing its colour.
 *
 * - `source` is the file's text, from `<svg` to `</svg>`; paste it in a template string.
 * - Later shapes cover earlier ones, as a viewer paints them; colours never overlap.
 * - Reads `<path>`, `<rect>`, `<circle>`, `<ellipse>`, `<polygon>`, groups,
 *   `transform`, `fill` and `fill-rule`; text, clones, gradients and strokes
 *   are refused with the fix.
 * - Centred on the `viewBox`, `height` thick; `width` is the drawing's width
 *   in mm, else its own mm, else one unit per mm.
 *
 * @example
 *     const logo = `<svg viewBox="0 0 40 20"><rect width="40" height="20" fill="#202020"/><circle cx="20" cy="10" r="6" fill="#f2f2ef"/></svg>`;
 *     const layers = svg(logo, 0.6, { width: 50 });
 *     const base = box(54, 29, 3).at(0, 0, 1.5);
 *     const on = Object.fromEntries(Object.entries(layers).map(([c, s]) => [c, s.at(0, 0, 3.3)]));
 *     return { tag: printedTogether({ base, ...on }) };
 *
 * @remarks
 * Fill opacity is ignored unless it is 0, and a stroke on a filled shape is
 * not built. Each colour is the union of its shapes less every later shape of
 * another colour that covers some of it, so a drawing of hundreds of
 * overlapping traced paths builds slowly. Arcs under a transform that stretches or mirrors them stay exact:
 * an ellipse is a certified curve entry, as `svgPath` builds one.
 */
export function svg(source: string, height: number, options: { width?: number; scale?: number } = {}): Record<string, Shape> {
  if (typeof source !== "string" || !source.includes("<svg")) {
    throw new Error("svg takes the SVG file's whole text, from <svg to </svg>, then a thickness in mm: svg(`<svg viewBox=\"0 0 40 20\">…</svg>`, 0.6); for one path's d, use svgPath");
  }
  requireSizes("svg", "svg takes the file's text, then a thickness in mm above zero: svg(text, 0.6)", [height], "above zero");
  if (!isObject(options)) throw new Error("svg's third argument is an options object, { width } or { scale }");
  const unknown = unknownKeys(options as Record<string, unknown>, ["width", "scale"], (key) => (key === "size" ? "width" : undefined));
  if (unknown) throw new Error(`svg's options ${unknown}; it takes \`width\` or \`scale\``);
  if (options.scale !== undefined && options.width !== undefined) throw new Error("svg takes scale or width, not both: width sets the scale");
  const drawing = readSvg(source);
  if (!drawing.shapes.length) throw new Error("svg found no filled shape in the file: every element is hidden, unfilled or a definition");
  const parsed = drawing.shapes.map((shape) => {
    let subpaths: SvgSegment[][];
    try {
      subpaths = parseSvgPath(shape.d);
    } catch (e) {
      throw new Error(`svg could not read ${shape.element}: ${(e as Error).message}`);
    }
    const polys = subpaths.map(svgFlatten);
    try {
      svgCrossings(polys);
    } catch (e) {
      throw new Error(`svg could not read ${shape.element}: ${(e as Error).message}`);
    }
    return { shape, subpaths, polys };
  });
  const corners = parsed.flatMap(({ shape, polys }) => polys.flat().map(([x, y]) => applyAffine(shape.transform, x, y)));
  const box = drawing.viewBox
    ? { minX: drawing.viewBox[0], minY: drawing.viewBox[1], maxX: drawing.viewBox[0] + drawing.viewBox[2], maxY: drawing.viewBox[1] + drawing.viewBox[3] }
    : drawing.size
      ? { minX: 0, minY: 0, maxX: drawing.size[0], maxY: drawing.size[1] }
      : {
          minX: Math.min(...corners.map((p) => p[0])),
          minY: Math.min(...corners.map((p) => p[1])),
          maxX: Math.max(...corners.map((p) => p[0])),
          maxY: Math.max(...corners.map((p) => p[1])),
        };
  const drawnWidth = box.maxX - box.minX;
  let scale = options.scale ?? drawing.mmPerUnit ?? 1;
  if (options.width !== undefined) {
    if (!(typeof options.width === "number" && options.width > 0)) throw new Error(`svg width is mm, above zero; got ${describeArgument(options.width)}`);
    scale = options.width / drawnWidth;
  }
  if (!(typeof scale === "number" && scale > 0 && Number.isFinite(scale))) throw new Error(`svg scale is mm per SVG unit, above zero; got ${describeArgument(scale)}`);
  const cx = (box.minX + box.maxX) / 2;
  const cy = (box.minY + box.maxY) / 2;
  const call = "svg(…)";
  const drawn = parsed.map(({ shape, subpaths, polys }) => {
    const m = shape.transform;
    const at = (x: number, y: number): [number, number] => {
      const [u, v] = applyAffine(m, x, y);
      // SVG's y points down the page; flipped, the drawing reads as seen from +Z.
      return [(u - cx) * scale, (cy - v) * scale];
    };
    const affine = { similar: isSimilarity(m), mirrored: m[0] * m[3] - m[1] * m[2] < 0 };
    const fills = svgFills(polys, shape.fillRule);
    const contours = subpaths.flatMap((segments, i) => {
      const { depth, solid } = fills[i];
      return solid === undefined ? [] : [{ depth, solid, entries: svgSection(segments, polys[i], at, affine) }];
    });
    if (!contours.some((c) => c.solid)) return undefined;
    const placed = polys.flat().map(([x, y]) => at(x, y));
    const bounds = {
      minX: Math.min(...placed.map((p) => p[0])),
      maxX: Math.max(...placed.map((p) => p[0])),
      minY: Math.min(...placed.map((p) => p[1])),
      maxY: Math.max(...placed.map((p) => p[1])),
    };
    const regions = new Map<number, SvgRegion>();
    const region = (sag: number): SvgRegion => {
      const known = regions.get(sag);
      if (known) return known;
      const flattened = svgRegion(subpaths.map((segments) => svgFlattenWithin(segments, at, sag)), shape.fillRule);
      regions.set(sag, flattened);
      return flattened;
    };
    let tall: Shape | undefined;
    return {
      color: shape.color,
      solid: outlineSolid(contours, height, `${call} ${shape.element}`),
      // Taller than the layer it cuts: with its ends in the layer's own planes the kernel loses cuts and leaves meshes open.
      cutter: () => (tall ??= outlineSolid(contours, height * 2, `${call} ${shape.element}`)),
      bounds,
      region,
    };
  });
  const overlap = (a: { minX: number; maxX: number; minY: number; maxY: number }, b: typeof a) =>
    a.minX < b.maxX && b.minX < a.maxX && a.minY < b.maxY && b.minY < a.maxY;
  const layers: Record<string, Shape[]> = {};
  drawn.forEach((shape, i) => {
    if (!shape) return;
    const covering: NonNullable<typeof shape>[] = [];
    for (const later of drawn.slice(i + 1)) {
      if (!later || later.color === shape.color || !overlap(shape.bounds, later.bounds)) continue;
      // Boxes that overlap say little of real art; the kernel refuses a cut that takes nothing, and one that leaves nothing.
      const over = svgCovering(shape.region, later.region);
      if (over === "whole") return;
      if (over === "part") covering.push(later);
    }
    const shown = covering.length ? shape.solid.cut(...covering.map((later) => later.cutter())) : shape.solid;
    (layers[shape.color] ??= []).push(shown);
  });
  return Object.fromEntries(
    Object.entries(layers).map(([color, shapes]) => [color, (shapes.length === 1 ? shapes[0] : union(...shapes)).material({ color })]),
  );
}

/** How `svgPath` reads its path. */
export interface SvgOptions {
  /** Millimetres per SVG unit; 1 by default. */
  scale?: number;
  /** The outline's width in mm, which sets the scale; the viewBox's width when there is one. */
  width?: number;
  /** The drawing's `viewBox`, `[x, y, w, h]`: the path is centred on it, not on itself, so paths sharing it line up as drawn. */
  viewBox?: [number, number, number, number];
  /** Which regions are filled: `"nonzero"` (SVG's default) or `"evenodd"`. */
  fillRule?: "nonzero" | "evenodd";
  /** Along a circle or a curve, or wrapped round a cylinder, cone or sphere: see `TextPlacement`. */
  on?: TextPlacement;
}

const SVG_KEYS = ["scale", "width", "viewBox", "fillRule", "on"];

type SvgPoint = [number, number];
type SvgSegment =
  | { kind: "line"; from: SvgPoint; to: SvgPoint }
  | { kind: "bezier"; from: SvgPoint; controls: SvgPoint[]; to: SvgPoint }
  | { kind: "arc"; from: SvgPoint; to: SvgPoint; cx: number; cy: number; rx: number; ry: number; phi: number; start: number; sweep: number };

/** Every closed subpath of an SVG path's `d`, in SVG coordinates. An open subpath is closed, as SVG fills it. */
function parseSvgPath(d: string): SvgSegment[][] {
  let i = 0;
  const fail = (what: string): never => {
    throw new Error(`svgPath could not read the path at character ${i}: ${what} (near ${JSON.stringify(d.slice(Math.max(0, i - 10), i + 10))})`);
  };
  const skip = () => {
    while (i < d.length && /[\s,]/.test(d[i])) i++;
  };
  const number = (): number => {
    skip();
    const match = /^[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/.exec(d.slice(i));
    if (!match) return fail("a number was expected");
    i += match[0].length;
    return Number(match[0]);
  };
  const flag = (): boolean => {
    skip();
    if (d[i] !== "0" && d[i] !== "1") return fail("an arc flag is 0 or 1");
    return d[i++] === "1";
  };
  const more = () => {
    skip();
    return i < d.length && /[-+.\d]/.test(d[i]);
  };
  const subpaths: SvgSegment[][] = [];
  let current: SvgSegment[] = [];
  let pen: SvgPoint = [0, 0];
  let start: SvgPoint = [0, 0];
  let lastControl: SvgPoint | undefined;
  let lastKind = "";
  const close = () => {
    if (current.length && (pen[0] !== start[0] || pen[1] !== start[1])) current.push({ kind: "line", from: pen, to: start });
    if (current.length) subpaths.push(current);
    current = [];
    pen = start;
  };
  const add = (segment: SvgSegment) => {
    const same = segment.from[0] === segment.to[0] && segment.from[1] === segment.to[1];
    if (!(segment.kind === "line" && same)) current.push(segment);
    pen = segment.to;
  };
  skip();
  while (i < d.length) {
    const command = d[i];
    if (!/[MmZzLlHhVvCcSsQqTtAa]/.test(command)) fail(`${JSON.stringify(command)} is not a path command`);
    i++;
    const relative = command === command.toLowerCase();
    const point = (): SvgPoint => {
      const x = number();
      const y = number();
      return relative ? [pen[0] + x, pen[1] + y] : [x, y];
    };
    let first = true;
    do {
      switch (command.toUpperCase()) {
        case "M":
          if (first) {
            close();
            pen = point();
            start = pen;
          } else add({ kind: "line", from: pen, to: point() });
          lastControl = undefined;
          break;
        case "Z":
          close();
          lastControl = undefined;
          break;
        case "L":
          add({ kind: "line", from: pen, to: point() });
          lastControl = undefined;
          break;
        case "H": {
          const x = number();
          add({ kind: "line", from: pen, to: [relative ? pen[0] + x : x, pen[1]] });
          lastControl = undefined;
          break;
        }
        case "V": {
          const y = number();
          add({ kind: "line", from: pen, to: [pen[0], relative ? pen[1] + y : y] });
          lastControl = undefined;
          break;
        }
        case "C": {
          const c1 = point();
          const c2 = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c1, c2], to });
          lastControl = c2;
          break;
        }
        case "S": {
          const c1: SvgPoint = lastControl && /[CS]/i.test(lastKind) ? [2 * pen[0] - lastControl[0], 2 * pen[1] - lastControl[1]] : pen;
          const c2 = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c1, c2], to });
          lastControl = c2;
          break;
        }
        case "Q": {
          const c = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c], to });
          lastControl = c;
          break;
        }
        case "T": {
          const c: SvgPoint = lastControl && /[QT]/i.test(lastKind) ? [2 * pen[0] - lastControl[0], 2 * pen[1] - lastControl[1]] : pen;
          add({ kind: "bezier", from: pen, controls: [c], to: point() });
          lastControl = c;
          break;
        }
        case "A": {
          const rx = Math.abs(number());
          const ry = Math.abs(number());
          const phi = (number() * Math.PI) / 180;
          const large = flag();
          const sweep = flag();
          const to = point();
          const arc = svgArc(pen, to, rx, ry, phi, large, sweep);
          if (arc) add(arc);
          else add({ kind: "line", from: pen, to });
          lastControl = undefined;
          break;
        }
      }
      lastKind = command;
      first = false;
    } while (command.toUpperCase() !== "Z" && more());
    skip();
  }
  close();
  return subpaths;
}

/** SVG's endpoint arc as centre, radii and angles (SVG 1.1, appendix F.6.5), radii grown if too small to reach. */
function svgArc(from: SvgPoint, to: SvgPoint, rx: number, ry: number, phi: number, large: boolean, sweep: boolean): SvgSegment | undefined {
  if (rx === 0 || ry === 0 || (from[0] === to[0] && from[1] === to[1])) return undefined;
  const cos = Math.cos(phi);
  const sin = Math.sin(phi);
  const hx = (from[0] - to[0]) / 2;
  const hy = (from[1] - to[1]) / 2;
  const x1 = cos * hx + sin * hy;
  const y1 = -sin * hx + cos * hy;
  const grow = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if (grow > 1) {
    rx *= Math.sqrt(grow);
    ry *= Math.sqrt(grow);
  }
  const numerator = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  const factor = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, numerator / (rx * rx * y1 * y1 + ry * ry * x1 * x1)));
  const cxp = (factor * rx * y1) / ry;
  const cyp = (-factor * ry * x1) / rx;
  const cx = cos * cxp - sin * cyp + (from[0] + to[0]) / 2;
  const cy = sin * cxp + cos * cyp + (from[1] + to[1]) / 2;
  const angle = (ux: number, uy: number, vx: number, vy: number) => Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  const start = angle(1, 0, (x1 - cxp) / rx, (y1 - cyp) / ry);
  let delta = angle((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
  if (!sweep && delta > 0) delta -= 2 * Math.PI;
  if (sweep && delta < 0) delta += 2 * Math.PI;
  return { kind: "arc", from, to, cx, cy, rx, ry, phi, start, sweep: delta };
}

function arcPoint(s: Extract<SvgSegment, { kind: "arc" }>, t: number): SvgPoint {
  const x = s.rx * Math.cos(t);
  const y = s.ry * Math.sin(t);
  return [s.cx + Math.cos(s.phi) * x - Math.sin(s.phi) * y, s.cy + Math.sin(s.phi) * x + Math.cos(s.phi) * y];
}

function bezierPoint(points: SvgPoint[], t: number): SvgPoint {
  let level = points;
  while (level.length > 1) level = level.slice(1).map((p, k) => [level[k][0] + (p[0] - level[k][0]) * t, level[k][1] + (p[1] - level[k][1]) * t]);
  return level[0];
}

/** The outline's bounding box, from each segment's ends and the exact extremes of its curves. */
function svgBounds(subpaths: SvgSegment[][]): { minX: number; maxX: number; minY: number; maxY: number } {
  const xs: number[] = [];
  const ys: number[] = [];
  const take = ([x, y]: SvgPoint) => {
    xs.push(x);
    ys.push(y);
  };
  for (const segment of subpaths.flat()) {
    take(segment.from);
    take(segment.to);
    if (segment.kind === "bezier") {
      const points = [segment.from, ...segment.controls, segment.to];
      for (const axis of [0, 1]) {
        const v = points.map((p) => p[axis]);
        // Roots of the derivative: linear for a quadratic, quadratic for a cubic.
        const roots: number[] = [];
        if (v.length === 3) {
          const den = v[0] - 2 * v[1] + v[2];
          if (den !== 0) roots.push((v[0] - v[1]) / den);
        } else {
          const a = -v[0] + 3 * v[1] - 3 * v[2] + v[3];
          const b = 2 * (v[0] - 2 * v[1] + v[2]);
          const c = v[1] - v[0];
          if (Math.abs(a) < 1e-12) {
            if (b !== 0) roots.push(-c / b);
          } else {
            const disc = b * b - 4 * a * c;
            if (disc >= 0) roots.push((-b + Math.sqrt(disc)) / (2 * a), (-b - Math.sqrt(disc)) / (2 * a));
          }
        }
        for (const t of roots) if (t > 0 && t < 1) take(bezierPoint(points, t));
      }
    } else if (segment.kind === "arc") {
      // Extremes of a rotated ellipse: where each coordinate's derivative in t is zero.
      const tx = Math.atan2(-segment.ry * Math.sin(segment.phi), segment.rx * Math.cos(segment.phi));
      const ty = Math.atan2(segment.ry * Math.cos(segment.phi), segment.rx * Math.sin(segment.phi));
      for (const base of [tx, ty]) {
        for (let k = -4; k <= 4; k++) {
          const t = base + k * Math.PI;
          const along = segment.sweep > 0 ? t - segment.start : segment.start - t;
          const span = Math.abs(segment.sweep);
          const wrapped = ((along % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
          if (wrapped > 0 && wrapped < span) take(arcPoint(segment, t));
        }
      }
    }
  }
  return { minX: Math.min(...xs), maxX: Math.max(...xs), minY: Math.min(...ys), maxY: Math.max(...ys) };
}

/** A subpath as a closed polyline, for which side of it things lie: 24 chords a curve. */
function svgFlatten(segments: SvgSegment[]): SvgPoint[] {
  const out: SvgPoint[] = [];
  for (const segment of segments) {
    out.push(segment.from);
    if (segment.kind === "line") continue;
    for (let s = 1; s < 24; s++) {
      const t = s / 24;
      out.push(segment.kind === "bezier" ? bezierPoint([segment.from, ...segment.controls, segment.to], t) : arcPoint(segment, segment.start + t * segment.sweep));
    }
  }
  return out;
}

function polygonArea(poly: SvgPoint[]): number {
  let area = 0;
  poly.forEach((p, i) => {
    const q = poly[(i + 1) % poly.length];
    area += p[0] * q[1] - q[0] * p[1];
  });
  return area / 2;
}

function pointInPolygon(point: SvgPoint, poly: SvgPoint[]): boolean {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > point[1] !== yj > point[1] && point[0] < ((xj - xi) * (point[1] - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/** Refuses subpaths that cross each other: which one is the hole would depend on where it was asked. */
function svgCrossings(polys: SvgPoint[][]): void {
  const boxes = polys.map((poly) => ({
    minX: Math.min(...poly.map((p) => p[0])),
    maxX: Math.max(...poly.map((p) => p[0])),
    minY: Math.min(...poly.map((p) => p[1])),
    maxY: Math.max(...poly.map((p) => p[1])),
  }));
  const cross = (a: SvgPoint, b: SvgPoint, c: SvgPoint, d: SvgPoint) => {
    const o = (p: SvgPoint, q: SvgPoint, r: SvgPoint) => (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    return o(a, b, c) * o(a, b, d) < 0 && o(c, d, a) * o(c, d, b) < 0;
  };
  for (let i = 0; i < polys.length; i++) {
    for (let j = i + 1; j < polys.length; j++) {
      const [p, q] = [boxes[i], boxes[j]];
      if (p.maxX < q.minX || q.maxX < p.minX || p.maxY < q.minY || q.maxY < p.minY) continue;
      for (let a = 0; a < polys[i].length; a++) {
        for (let b = 0; b < polys[j].length; b++) {
          if (cross(polys[i][a], polys[i][(a + 1) % polys[i].length], polys[j][b], polys[j][(b + 1) % polys[j].length])) {
            throw new Error(`svgPath's subpaths ${i + 1} and ${j + 1} cross each other near (${polys[i][a].map((v) => +v.toFixed(2)).join(", ")}); outlines may nest but not cross. Inkscape's Path › Union merges them.`);
          }
        }
      }
    }
  }
}

/** A filled shape as straight edges in mm, for asking what it covers: `ax, ay, bx, by` for each, as flat as the sandbox needs to be quick. */
interface SvgRegion {
  edges: number[];
  fillRule: "nonzero" | "evenodd";
  bounds: { minX: number; maxX: number; minY: number; maxY: number };
}

function svgRegion(polys: SvgPoint[][], fillRule: "nonzero" | "evenodd"): SvgRegion {
  const edges: number[] = [];
  const bounds = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity };
  for (const poly of polys) {
    for (let i = 0; i < poly.length; i++) {
      const from = poly[i];
      const to = poly[(i + 1) % poly.length];
      edges.push(from[0], from[1], to[0], to[1]);
      bounds.minX = Math.min(bounds.minX, from[0]);
      bounds.maxX = Math.max(bounds.maxX, from[0]);
      bounds.minY = Math.min(bounds.minY, from[1]);
      bounds.maxY = Math.max(bounds.maxY, from[1]);
    }
  }
  return { edges, fillRule, bounds };
}

/** A subpath as points through `at`, its chords within `sag` mm of its curves. */
function svgFlattenWithin(segments: SvgSegment[], at: (x: number, y: number) => [number, number], sag: number): SvgPoint[] {
  const out: SvgPoint[] = [];
  for (const segment of segments) {
    out.push(at(segment.from[0], segment.from[1]));
    if (segment.kind === "line") continue;
    const point = (t: number): SvgPoint => {
      const [x, y] = segment.kind === "bezier" ? bezierPoint([segment.from, ...segment.controls, segment.to], t) : arcPoint(segment, segment.start + t * segment.sweep);
      return at(x, y);
    };
    const probes = Array.from({ length: 9 }, (_, k) => point(k / 8));
    // A chord over 1/8 of the curve stands off it by about an eighth of the second difference, and by the square of how finely it is cut.
    const bend = Math.max(...probes.slice(2).map((p, k) => Math.hypot(p[0] - 2 * probes[k + 1][0] + probes[k][0], p[1] - 2 * probes[k + 1][1] + probes[k][1])));
    const steps = Math.min(512, Math.max(2, Math.ceil(8 * Math.sqrt(bend / 8 / sag))));
    for (let s = 1; s < steps; s++) out.push(point(s / steps));
  }
  return out;
}

function inSvgRegion(x: number, y: number, { edges, fillRule }: SvgRegion): boolean {
  let winding = 0;
  let crossings = 0;
  for (let i = 0; i < edges.length; i += 4) {
    const ay = edges[i + 1];
    const by = edges[i + 3];
    if (ay > y === by > y) continue;
    if (x >= edges[i] + ((edges[i + 2] - edges[i]) * (y - ay)) / (by - ay)) continue;
    crossings++;
    winding += by > ay ? 1 : -1;
  }
  return fillRule === "evenodd" ? crossings % 2 === 1 : winding !== 0;
}

/** Whether a point stands more than `reach` from the region's outline. */
function clearOfSvgOutline(x: number, y: number, { edges }: SvgRegion, reach: number): boolean {
  for (let i = 0; i < edges.length; i += 4) {
    const ax = edges[i];
    const ay = edges[i + 1];
    const bx = edges[i + 2];
    const by = edges[i + 3];
    if ((ax < bx ? ax : bx) - reach > x || (ax > bx ? ax : bx) + reach < x || (ay < by ? ay : by) - reach > y || (ay > by ? ay : by) + reach < y) continue;
    const dx = bx - ax;
    const dy = by - ay;
    const along = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
    const ox = x - ax - along * dx;
    const oy = y - ay - along * dy;
    if (ox * ox + oy * oy <= reach * reach) return false;
  }
  return true;
}

/**
 * Where `region`'s outline runs against `other`: `inside` it or `outside` it
 * by more than `reach`, or `near` its outline. Asked at three points on every
 * piece `other`'s outline cuts it into, until both sides have been seen.
 */
function svgOutlineAgainst(region: SvgRegion, other: SvgRegion, reach: number): { inside: boolean; outside: boolean; near: boolean } {
  const seen = { inside: false, outside: false, near: false };
  const { edges } = region;
  const { edges: others, bounds } = other;
  for (let i = 0; i < edges.length; i += 4) {
    const ax = edges[i];
    const ay = edges[i + 1];
    const bx = edges[i + 2];
    const by = edges[i + 3];
    const minX = ax < bx ? ax : bx;
    const maxX = ax > bx ? ax : bx;
    const minY = ay < by ? ay : by;
    const maxY = ay > by ? ay : by;
    if (minX > bounds.maxX + reach || maxX < bounds.minX - reach || minY > bounds.maxY + reach || maxY < bounds.minY - reach) {
      seen.outside = true;
      if (seen.inside) return seen;
      continue;
    }
    const dx = bx - ax;
    const dy = by - ay;
    const square = dx * dx + dy * dy || 1;
    const cuts = [0, 1];
    for (let k = 0; k < others.length; k += 4) {
      const cx = others[k];
      const cy = others[k + 1];
      const ex = others[k + 2] - cx;
      const ey = others[k + 3] - cy;
      if ((ex > 0 ? cx : cx + ex) > maxX || (ex > 0 ? cx + ex : cx) < minX || (ey > 0 ? cy : cy + ey) > maxY || (ey > 0 ? cy + ey : cy) < minY) continue;
      const turn = dx * ey - dy * ex;
      const crossing = turn !== 0 ? ((cx - ax) * ey - (cy - ay) * ex) / turn : -1;
      if (crossing > 0 && crossing < 1) cuts.push(crossing);
      // A corner of the other outline on this edge, where two outlines part after running together.
      const corner = ((cx - ax) * dx + (cy - ay) * dy) / square;
      if (corner > 0 && corner < 1) cuts.push(corner);
    }
    if (cuts.length > 2) cuts.sort((p, q) => p - q);
    for (let k = 1; k < cuts.length; k++) {
      const piece = cuts[k] - cuts[k - 1];
      if (piece < 1e-9) continue;
      for (let s = 0.25; s < 1; s += 0.25) {
        const along = cuts[k - 1] + s * piece;
        const x = ax + along * dx;
        const y = ay + along * dy;
        const side = inSvgRegion(x, y, other) ? "inside" : "outside";
        if (seen[side] && seen.near) continue;
        if (clearOfSvgOutline(x, y, other, reach)) seen[side] = true;
        else seen.near = true;
        if (seen.inside && seen.outside) return seen;
      }
    }
  }
  return seen;
}

/** A point well inside the region: the middle of its widest run along a few level lines. */
function insideSvgRegion(region: SvgRegion): SvgPoint | undefined {
  const { edges, bounds } = region;
  let best: SvgPoint | undefined;
  let widest = 0;
  for (let k = 1; k < 16; k++) {
    const y = bounds.minY + ((bounds.maxY - bounds.minY) * (k + 0.137)) / 16;
    const xs: number[] = [];
    for (let i = 0; i < edges.length; i += 4) {
      if (edges[i + 1] > y !== edges[i + 3] > y) xs.push(edges[i] + ((edges[i + 2] - edges[i]) * (y - edges[i + 1])) / (edges[i + 3] - edges[i + 1]));
    }
    xs.sort((p, q) => p - q);
    for (let i = 1; i < xs.length; i++) {
      const x = (xs[i - 1] + xs[i]) / 2;
      if (xs[i] - xs[i - 1] > widest && inSvgRegion(x, y, region)) {
        widest = xs[i] - xs[i - 1];
        best = [x, y];
      }
    }
  }
  return best;
}

/** How closely two outlines are told apart, coarse first: mm of chord sag, and mm of overlap that counts as one. */
const SVG_COVER_TOLERANCES = [
  { sag: 0.02, reach: 0.08 },
  { sag: 0.0005, reach: 0.002 },
];

/**
 * Whether `later` covers none of `shape`, part of it, or the whole. Shapes
 * that only share an outline cover none: 2 µm of overlap is the least that
 * counts, under what the kernel would cut and far under what a printer lays.
 */
function svgCovering(shape: (sag: number) => SvgRegion, later: (sag: number) => SvgRegion): "none" | "part" | "whole" {
  let found: "none" | "part" | "whole" = "none";
  for (const { sag, reach } of SVG_COVER_TOLERANCES) {
    const a = shape(sag);
    const b = later(sag);
    const ofA = svgOutlineAgainst(a, b, reach);
    if (ofA.inside && ofA.outside) return "part";
    const ofB = svgOutlineAgainst(b, a, reach);
    if (ofB.inside) return "part";
    const held = (region: SvgRegion, holder: SvgRegion) => {
      const middle = insideSvgRegion(region);
      return middle !== undefined && inSvgRegion(middle[0], middle[1], holder) && clearOfSvgOutline(middle[0], middle[1], holder, reach);
    };
    const overlaps = ofA.inside || held(a, b) || held(b, a);
    found = !overlaps ? "none" : ofA.outside ? "part" : "whole";
    // Settled unless the two outlines run closer together than this pass can tell.
    if (found === "part" || (found === "none" && !ofA.near && !ofB.near)) return found;
  }
  return found;
}

/** A subpath as an anticlockwise section, in mm. */
function svgSection(
  segments: SvgSegment[],
  poly: SvgPoint[],
  at: (x: number, y: number) => [number, number],
  affine: { similar: boolean; mirrored: boolean } = { similar: true, mirrored: false },
): SectionEntry[] {
  // The y flip in `at` turns an SVG anticlockwise subpath clockwise, and a mirror in it turns it back.
  const reversed = polygonArea(poly) > 0 !== affine.mirrored;
  const ordered: SvgSegment[] = reversed
    ? segments
        .slice()
        .reverse()
        .map((s) =>
          s.kind === "line"
            ? { kind: "line", from: s.to, to: s.from }
            : s.kind === "bezier"
              ? { kind: "bezier", from: s.to, controls: s.controls.slice().reverse(), to: s.from }
              : { ...s, from: s.to, to: s.from, start: s.start + s.sweep, sweep: -s.sweep },
        )
    : segments;
  const entries: SectionEntry[] = [];
  for (const segment of ordered) {
    if (segment.kind === "arc" && (!affine.similar || Math.abs(segment.rx - segment.ry) > 1e-9 * Math.max(segment.rx, segment.ry))) {
      // An ellipse, or a circle `at` stretches into one: a curve entry whose ends are the arc's own, so no corner before it.
      const { cx, cy, rx, ry, phi } = segment;
      const c = Math.cos(phi);
      const s = Math.sin(phi);
      const [ox, oy] = at(cx, cy);
      const [ux, uy] = at(cx + c, cy + s).map((v, k) => v - [ox, oy][k]);
      const [vx, vy] = at(cx - s, cy + c).map((v, k) => v - [ox, oy][k]);
      entries.push({
        curve: (t: number) => [ox + ux * rx * Math.cos(t) + vx * ry * Math.sin(t), oy + uy * rx * Math.cos(t) + vy * ry * Math.sin(t)],
        derivative: (t: number) => [-ux * rx * Math.sin(t) + vx * ry * Math.cos(t), -uy * rx * Math.sin(t) + vy * ry * Math.cos(t)],
        // The fourth derivative of a point on an ellipse is the point itself, about the centre.
        fourth: () => Math.hypot(ux, uy) * Math.max(rx, ry),
        from: segment.start,
        to: segment.start + segment.sweep,
        tolerance: 0.001,
      });
      continue;
    }
    entries.push(at(segment.from[0], segment.from[1]));
    if (segment.kind === "bezier") entries.push({ bezier: segment.controls.map(([x, y]) => at(x, y)) });
    else if (segment.kind === "arc") {
      const middle = arcPoint(segment, segment.start + segment.sweep / 2);
      entries.push({ through: at(middle[0], middle[1]) });
    }
  }
  return entries;
}

/**
 * Regions as one solid: each contour extruded, in order of how deeply it is
 * nested, the material ones unioned and the holes cut.
 */
function outlineSolid(contours: { entries: SectionEntry[]; depth: number; solid: boolean }[], height: number, call: string): Shape {
  const byDepth: { solid: Shape[]; hole: Shape[] }[] = [];
  for (const contour of contours) {
    const level = (byDepth[contour.depth] ??= { solid: [], hole: [] });
    (contour.solid ? level.solid : level.hole).push(extrude(contour.entries, height));
  }
  let shape: Shape | undefined;
  for (const level of byDepth) {
    if (!level) continue;
    if (level.solid.length) shape = shape ? shape.union(...level.solid) : level.solid.length === 1 ? level.solid[0] : union(...level.solid);
    if (level.hole.length && shape) shape = shape.cut(...level.hole);
  }
  if (!shape) throw new Error(`${call} fills nothing: every outline is a hole`);
  return shape;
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
 * - A surface has area and free edges, no volume; `.thicken(t)` makes it a
 *   solid.
 *
 * @example
 *     // an L-shaped sheet, 30 + 20 long and 40 tall: 2000 mm²
 *     return surfaceExtrude([[0, 0], [30, 0], [30, 20]], 40);
 * @example surfaceExtrude([[0, 0], { spline: [[10, 6], [20, -6]] }, [30, 0]], 40)  // a wavy sheet
 */
export function surfaceExtrude(curve: SectionEntry[], height: number, options: CurveOptions = {}): Shape {
  curveOptions(options, ["closed"], "surfaceExtrude");
  const closed = options.closed ?? false;
  const drawn = checkCurve(curve, closed, "surfaceExtrude curve");
  if (!(typeof height === "number" && Number.isFinite(height) && height > 0)) {
    throw new Error(`surfaceExtrude height is a positive length in mm; got ${JSON.stringify(height)}`);
  }
  return new Shape(() => ({ op: "surface_extrude", curve: drawn, ...(closed ? { closed } : {}), height }), []);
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

// ---------------------------------------------------------------------------
// Generative work. A part that runs a simulation to produce its sections does
// real computation before the kernel sees anything. The sandbox that runs a
// model's script counts that work rather than timing it, so a part passes or
// fails identically on any machine; `globalThis.__parcadNative` is how the
// sandbox is reached, and where it is absent (the editor, `tools/run.ts`) the
// same answer is computed in JavaScript.
// ---------------------------------------------------------------------------

type ParcadNative = {
  scriptBudget?: (multiple: number) => void;
  reactionDiffusion?: (model: string, a: number[], b: number[], numbers: number[]) => [number[], number[]];
  outlineCrossings?: (points: [number, number][]) => [number, number][];
  outlineGaps?: (points: [number, number][], ignoreWithin: number, upTo: number) => number[];
};

const parcadNative = (): ParcadNative =>
  ((globalThis as { __parcadNative?: ParcadNative }).__parcadNative ?? {});

/** The most `scriptBudget` accepts; `MAX_WORK_MULTIPLE` in script.rs. */
const MAX_SCRIPT_BUDGET = 10;

/**
 * Let this script do `multiple` times the default work: the first line of a
 * part that runs a simulation, a growth or a search.
 *
 * - `multiple` is a whole number from 1 to 10; calling again only raises it.
 * - Work is counted in interpreter steps, not timed: the default is 600
 *   million, far more than a drawn part uses. A refusal says how much was
 *   allowed. `evaluate_part`'s `timeout_s` does not raise it.
 *
 * @example
 *     scriptBudget(8);
 *     return box(10, 10, 10);
 *
 * @remarks
 * Steps are function calls plus loop iterations, so a part that builds once
 * builds on every machine however busy. Where no budget applies (the
 * editor's own preview) it does nothing.
 */
export function scriptBudget(multiple: number): void {
  if (!(Number.isInteger(multiple) && multiple >= 1 && multiple <= MAX_SCRIPT_BUDGET)) {
    throw new Error(
      `scriptBudget takes a whole multiple of the default work from 1 to ${MAX_SCRIPT_BUDGET}, ` +
        `e.g. scriptBudget(4); got ${JSON.stringify(multiple)}`,
    );
  }
  parcadNative().scriptBudget?.(multiple);
}

// Each helper below runs natively in the sandbox and as the JavaScript beside
// it everywhere else. The two do the same float operations in the same order
// (`crates/parcad-host/src/generative.rs`), so both give the same bits.

/** A two-species reaction-diffusion run: see {@link simulateReactionDiffusion}. */
export interface ReactionDiffusionOptions {
  /**
   * `"gierer-meinhardt"`: `a` is the activator and `b` the inhibitor,
   * `a' = Da∇²a + rho·a²/(b·(1 + kappa·a²)) − decay[0]·a + source[0]` and
   * `b' = Db∇²b + rho·a² − decay[1]·b + source[1]`.
   * `"gray-scott"`: `a` is the substrate and `b` the reactant,
   * `a' = Da∇²a − a·b² + feed·(1 − a)` and `b' = Db∇²b + a·b² − (feed + kill)·b`.
   */
  model: "gierer-meinhardt" | "gray-scott";
  /** `n` cells around a ring, or `[width, height]` cells on a grid that wraps both ways, stored row by row. */
  size: number | [number, number];
  /** Starting values, one per cell. Seed the noise with the script's own seeded generator. */
  a: number[];
  b: number[];
  /** `[Da, Db]`, in cells² per unit time. */
  diffusion: [number, number];
  /** The explicit time step; refused when it is too long for the diffusion to stay stable. */
  dt: number;
  steps: number;
  /** Gierer–Meinhardt only: production, default 1. */
  rho?: number;
  /** Gierer–Meinhardt only: activator saturation, default 0; larger widens the peaks. */
  kappa?: number;
  /** Gierer–Meinhardt only: `[decay of a, decay of b]`, default `[1, 1]`. */
  decay?: [number, number];
  /** Gierer–Meinhardt only: `[basal production of a, of b]`, default `[0, 0]`. */
  source?: [number, number];
  /** Gray–Scott only: the feed rate. */
  feed?: number;
  /** Gray–Scott only: the kill rate. */
  kill?: number;
}

/**
 * Run a reaction-diffusion field to the pattern it settles into (Turing
 * spots, stripes, lobes) and return both fields, `{ a, b }`, one value per
 * cell: what a generative part grows its outline from.
 *
 * - `size: n` is a ring of cells, `size: [w, h]` a grid that wraps both
 *   ways; see `ReactionDiffusionOptions`.
 * - A `dt` too long to stay stable is refused naming the longest that is; a
 *   run that diverges is refused too.
 * - Seed the starting noise deterministically, never with `Math.random`.
 *
 * @example
 *     const cells = 100;
 *     const noise = Array.from({ length: cells }, (_, i) => 1 + 0.01 * Math.sin(i * 7.3));
 *     const { a } = simulateReactionDiffusion({
 *       model: "gierer-meinhardt", size: cells, a: noise, b: noise.map(() => 1),
 *       diffusion: [0.3, 60], dt: 0.2 / 60, steps: 12000,
 *       kappa: 0.05, decay: [1, 1.2], source: [0.01, 0],
 *     });
 *     // a ring whose radius swells where the activator peaks
 *     const ring = a.map((v, i) => [(20 + v) * Math.cos((2 * Math.PI * i) / cells), (20 + v) * Math.sin((2 * Math.PI * i) / cells)]);
 *     return extrude([{ fit: ring, tolerance: 0.05 }], 5);
 *
 * @remarks
 * Explicit Euler steps. In the sandbox it runs natively and costs one step
 * of the script's budget per cell per step, several times less than the same
 * loop written in the script; the answer is the same to the bit.
 */
export function simulateReactionDiffusion(options: ReactionDiffusionOptions): { a: number[]; b: number[] } {
  const where = "simulateReactionDiffusion";
  const { model, size, a, b, diffusion, dt, steps } = options;
  const own: Record<string, string[]> = {
    "gierer-meinhardt": ["rho", "kappa", "decay", "source"],
    "gray-scott": ["feed", "kill"],
  };
  if (!(model in own)) {
    throw new Error(`${where}: model is "gierer-meinhardt" or "gray-scott", not ${JSON.stringify(model)}`);
  }
  const common = ["model", "size", "a", "b", "diffusion", "dt", "steps"];
  for (const key of Object.keys(options)) {
    if (!common.includes(key) && !own[model].includes(key)) {
      throw new Error(`${where}: ${key} is not an option of ${model}, which takes ${own[model].join(", ")}`);
    }
  }
  const [width, height] = typeof size === "number" ? [size, 1] : size;
  if (!(Number.isInteger(width) && Number.isInteger(height) && width >= 1 && height >= 1)) {
    throw new Error(`${where}: size is a cell count or [width, height] in whole cells; got ${JSON.stringify(size)}`);
  }
  const cells = width * height;
  for (const [name, field] of [["a", a], ["b", b]] as const) {
    if (!Array.isArray(field) || field.length !== cells || !field.every(Number.isFinite)) {
      throw new Error(`${where}: ${name} must be ${cells} finite numbers, one per cell`);
    }
  }
  const finite = (v: unknown, name: string, min = -Infinity): number => {
    if (typeof v !== "number" || !Number.isFinite(v) || v < min) {
      throw new Error(`${where}: ${name} must be a finite number${min > -Infinity ? ` of at least ${min}` : ""}; got ${JSON.stringify(v)}`);
    }
    return v;
  };
  const pair = (v: unknown, name: string, fallback?: [number, number]): [number, number] => {
    if (v === undefined && fallback) return fallback;
    if (!Array.isArray(v) || v.length !== 2) throw new Error(`${where}: ${name} is a pair [for a, for b]`);
    return [finite(v[0], `${name}[0]`), finite(v[1], `${name}[1]`)];
  };
  const [da, db] = pair(diffusion, "diffusion");
  finite(da, "diffusion[0]", 0);
  finite(db, "diffusion[1]", 0);
  if (!(finite(dt, "dt") > 0)) throw new Error(`${where}: dt must be more than 0`);
  if (!(Number.isInteger(steps) && steps >= 0)) {
    throw new Error(`${where}: steps is a whole number of steps; got ${JSON.stringify(steps)}`);
  }
  const neighbours = height === 1 ? 2 : 4;
  const fastest = Math.max(da, db);
  if (dt * fastest * neighbours > 1) {
    throw new Error(
      `${where}: dt ${dt} is too long for diffusion ${fastest} to stay stable; ` +
        `explicit steps need dt at most ${1 / (fastest * neighbours)} here — take more, shorter steps`,
    );
  }
  const kinetics =
    model === "gierer-meinhardt"
      ? [
          finite(options.rho ?? 1, "rho"),
          finite(options.kappa ?? 0, "kappa"),
          ...pair(options.decay, "decay", [1, 1]),
          ...pair(options.source, "source", [0, 0]),
        ]
      : [finite(options.feed, "feed"), finite(options.kill, "kill")];
  const numbers = [width, height, dt, steps, da, db, ...kinetics];

  const native = parcadNative().reactionDiffusion;
  const [na, nb] = native
    ? native(model, a, b, numbers)
    : reactionDiffusionInScript(model, width, height, [...a], [...b], numbers);
  if (!na.every(Number.isFinite) || !nb.every(Number.isFinite)) {
    throw new Error(
      `${where}: the run diverged — a value left the finite numbers. The reaction is too fast for dt ` +
        `${dt}; halve dt and double steps, or check that b starts above zero`,
    );
  }
  return { a: na, b: nb };
}

function reactionDiffusionInScript(
  model: string,
  width: number,
  height: number,
  a: number[],
  b: number[],
  numbers: number[],
): [number[], number[]] {
  const [, , dt, steps, da, db, p0, p1, p2, p3, p4, p5] = numbers;
  const cells = width * height;
  const na = new Array<number>(cells).fill(0);
  const nb = new Array<number>(cells).fill(0);
  for (let s = 0; s < steps; s++) {
    for (let y = 0; y < height; y++) {
      const up = (y === 0 ? height - 1 : y - 1) * width;
      const down = (y + 1 === height ? 0 : y + 1) * width;
      const row = y * width;
      for (let x = 0; x < width; x++) {
        const i = row + x;
        const l = row + (x === 0 ? width - 1 : x - 1);
        const r = row + (x + 1 === width ? 0 : x + 1);
        const ai = a[i];
        const bi = b[i];
        const la = height === 1 ? a[l] + a[r] - 2.0 * ai : a[l] + a[r] + a[up + x] + a[down + x] - 4.0 * ai;
        const lb = height === 1 ? b[l] + b[r] - 2.0 * bi : b[l] + b[r] + b[up + x] + b[down + x] - 4.0 * bi;
        if (model === "gierer-meinhardt") {
          const a2 = ai * ai;
          na[i] = ai + dt * (da * la + (p0 * a2) / (bi * (1.0 + p1 * a2)) - p2 * ai + p4);
          nb[i] = bi + dt * (db * lb + p0 * a2 - p3 * bi + p5);
        } else {
          const abb = ai * bi * bi;
          na[i] = ai + dt * (da * la - abb + p0 * (1.0 - ai));
          nb[i] = bi + dt * (db * lb + abb - (p0 + p1) * bi);
        }
      }
    }
    for (let i = 0; i < cells; i++) {
      a[i] = na[i];
      b[i] = nb[i];
    }
  }
  return [a, b];
}

function outlinePoints(points: [number, number][], where: string): [number, number][] {
  if (
    !Array.isArray(points) ||
    !points.every((p) => Array.isArray(p) && p.length === 2 && Number.isFinite(p[0]) && Number.isFinite(p[1]))
  ) {
    throw new Error(`${where}: an outline is a list of [x, y] points, closing itself`);
  }
  return points;
}

function outlineOrient(p: number[], q: number[], r: number[]): number {
  return (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
}

function outlineWithin(p: number[], q: number[], r: number[]): boolean {
  return (
    r[0] >= Math.min(p[0], q[0]) && r[0] <= Math.max(p[0], q[0]) &&
    r[1] >= Math.min(p[1], q[1]) && r[1] <= Math.max(p[1], q[1])
  );
}

function segmentsMeet(p1: number[], p2: number[], p3: number[], p4: number[]): boolean {
  const d1 = outlineOrient(p3, p4, p1);
  const d2 = outlineOrient(p3, p4, p2);
  const d3 = outlineOrient(p1, p2, p3);
  const d4 = outlineOrient(p1, p2, p4);
  if (((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))) return true;
  return (
    (d1 === 0 && outlineWithin(p3, p4, p1)) ||
    (d2 === 0 && outlineWithin(p3, p4, p2)) ||
    (d3 === 0 && outlineWithin(p1, p2, p3)) ||
    (d4 === 0 && outlineWithin(p1, p2, p4))
  );
}

/**
 * Where a closed outline of points crosses or touches itself: every pair
 * `[i, j]`, `i < j`, of segments that meet without being neighbours, sorted.
 *
 * - Segment `i` runs from point `i` to point `i + 1`, the last back to the
 *   first.
 * - Empty for a clean loop: the check a growth or offset loop makes after
 *   every move.
 *
 * @example
 *     // a bow tie: its two diagonals, segments 1 and 3, cross at [5, 5]
 *     const bow = [[0, 0], [10, 0], [0, 10], [10, 10]];
 *     const pairs = outlineCrossings(bow); // [[1, 3]]
 *     return box(10, 10, 2 * pairs.length);
 *
 * @remarks
 * In the sandbox it runs natively over a spatial grid, so a script needs no
 * grid of its own.
 */
export function outlineCrossings(points: [number, number][]): [number, number][] {
  outlinePoints(points, "outlineCrossings");
  const native = parcadNative().outlineCrossings;
  if (native) return native(points);
  const n = points.length;
  const pairs: [number, number][] = [];
  if (n < 4) return pairs;
  for (let i = 0; i < n; i++) {
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue;
      if (segmentsMeet(points[i], points[(i + 1) % n], points[j], points[(j + 1) % n])) pairs.push([i, j]);
    }
  }
  return pairs;
}

/**
 * For each point of a closed outline of points, the width of the gap it
 * faces: the distance to the nearest part of the outline that is at least
 * `ignoreWithin` mm away along the outline.
 *
 * - `ignoreWithin` leaves out the point's own stretch of curve; set it to
 *   about the narrowest gap you care about.
 * - Gaps wider than `upTo` (default: no limit), and points with nothing far
 *   enough along, come back as `Infinity`.
 *
 * @example
 *     // a U: its two arms face each other across a 4 mm slot
 *     const u = [[0, 0], [14, 0], [14, 20], [9, 20], [9, 5], [5, 5], [5, 20], [0, 20]];
 *     const narrowest = Math.min(...outlineGaps(u, { ignoreWithin: 6, upTo: 10 })); // 4, at [9, 20] and [5, 20]
 *     return extrude(u, narrowest);
 *
 * @remarks
 * A lobe growing toward its neighbour, or a slot a wall must fit into, is a
 * gap narrower than it should be. In the sandbox it runs natively over a
 * spatial grid, so a script needs no grid of its own.
 */
export function outlineGaps(
  points: [number, number][],
  options: { ignoreWithin: number; upTo?: number },
): number[] {
  outlinePoints(points, "outlineGaps");
  const { ignoreWithin, upTo = Infinity } = options ?? ({} as { ignoreWithin: number });
  if (!(typeof ignoreWithin === "number" && Number.isFinite(ignoreWithin) && ignoreWithin >= 0)) {
    throw new Error(
      `outlineGaps: ignoreWithin is the length of outline either side of a point to leave out, in mm, ` +
        `0 or more — e.g. outlineGaps(ring, { ignoreWithin: 6 }); got ${JSON.stringify(ignoreWithin)}`,
    );
  }
  if (!(typeof upTo === "number" && upTo >= 0)) {
    throw new Error(`outlineGaps: upTo is a distance in mm, 0 or more; got ${JSON.stringify(upTo)}`);
  }
  const native = parcadNative().outlineGaps;
  if (native) return native(points, ignoreWithin, upTo);
  const n = points.length;
  if (n < 3) return points.map(() => Infinity);
  const run = [0];
  for (let k = 0; k < n; k++) {
    const p = points[k];
    const q = points[(k + 1) % n];
    const dx = q[0] - p[0];
    const dy = q[1] - p[1];
    run.push(run[k] + Math.sqrt(dx * dx + dy * dy));
  }
  const total = run[n];
  return points.map((p, i) => {
    let best = Infinity;
    for (let j = 0; j < n; j++) {
      let along = 0;
      if (i !== j && i !== (j + 1) % n) {
        let ahead = run[j] - run[i];
        if (ahead < 0) ahead += total;
        let behind = run[i] - run[j + 1];
        if (behind < 0) behind += total;
        along = Math.min(ahead, behind);
      }
      if (along < ignoreWithin) continue;
      const a = points[j];
      const b = points[(j + 1) % n];
      const vx = b[0] - a[0];
      const vy = b[1] - a[1];
      const length2 = vx * vx + vy * vy;
      let t = length2 > 0 ? ((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / length2 : 0;
      t = Math.min(Math.max(t, 0), 1);
      const dx = p[0] - (a[0] + t * vx);
      const dy = p[1] - (a[1] + t * vy);
      const d = Math.sqrt(dx * dx + dy * dy);
      if (d < best) best = d;
    }
    return best > upTo ? Infinity : best;
  });
}

// ---------------------------------------------------------------------------
// Flattening
// ---------------------------------------------------------------------------

/** @internal The flattened graph `build` returns. */
export interface Doc {
  units: "mm";
  root: number;
  nodes: Record<string, unknown>[];
  /** Features the graph uses that an older host cannot read; see {@link GRAPH_FEATURES}. */
  requires?: Requirement[];
  /** The part's own checks, judged on every build; see {@link Check}. */
  checks?: Check[];
  /** Bodies that move together on one drive, every law sampled into knots; see {@link Mechanism}. */
  mechanism?: GraphMechanism;
  /** What the part is for, judged on every build; see {@link brief}. */
  brief?: Brief;
  /** The frames the bodies name, where each body is returned, for the kernel to measure; see {@link Shape.anchor}. */
  anchors?: GraphAnchor[];
}

/** @internal An anchor as the graph carries it: inert, measured against its body and nothing more. */
export interface GraphAnchor {
  name: string;
  /** The named body it is on; absent for a part in one shape. */
  body?: string;
  origin: Vec3;
  z: Vec3;
}

/** @internal A feature a graph needs, in words a host that has never heard of it can print. */
export interface Requirement {
  feature: string;
  /** The last release that cannot read it. */
  after: string;
  what: string;
}

type GraphNode = Record<string, unknown>;

function sectionEntriesOf(node: GraphNode): unknown[] {
  const lists: unknown[] = [node.profile, node.curve];
  if (Array.isArray(node.sections)) {
    for (const section of node.sections) lists.push((section as GraphNode)?.outline, (section as GraphNode)?.curve);
  }
  const entries: unknown[] = [];
  const walk = (list: unknown) => {
    if (!Array.isArray(list)) return;
    for (const entry of list) {
      entries.push(entry);
      if (entry && typeof entry === "object" && !Array.isArray(entry) && "inset" in entry) {
        walk((entry as GraphNode).inset);
      }
    }
  };
  lists.forEach(walk);
  return entries;
}

function entryHas(node: GraphNode, key: string): boolean {
  return sectionEntriesOf(node).some((e) => !!e && typeof e === "object" && !Array.isArray(e) && key in e);
}

/**
 * Every graph feature a host released before it cannot read, and how to spot
 * it in a node. A host refuses a graph that requires an id it does not know,
 * by name, instead of failing on the field or silently dropping it. Adding a
 * graph feature means a row here and an id in `FEATURES` in
 * `crates/parcad-core/src/envelope.rs`; a host test holds the two together.
 * Not exported: every export is a name every part sees.
 */
const GRAPH_FEATURES: (Requirement & { uses: (node: GraphNode) => boolean; doc?: (doc: Doc) => boolean })[] = [
  {
    feature: "part-checks",
    after: "0.0.9",
    what: "checks carried in the part (checks: [...] beside the bodies)",
    uses: () => false,
    doc: (doc) => (doc.checks?.length ?? 0) > 0,
  },
  {
    feature: "request-checks",
    after: "0.0.13",
    what: "checks of the request's numbers (size: { is }, holes, feature)",
    uses: () => false,
    doc: (doc) => (doc.checks ?? []).some((c) => c.holes !== undefined || c.feature !== undefined || c.size?.is !== undefined),
  },
  {
    feature: "motion-checks",
    after: "0.0.13",
    what: "checks over a motion (turns, slides)",
    uses: () => false,
    doc: (doc) => (doc.checks ?? []).some((c) => c.turns !== undefined || c.slides !== undefined),
  },
  {
    feature: "mechanism",
    after: "0.0.14",
    what: "a mechanism: bodies that move together on one drive, and the moves and pushes checks over it",
    uses: () => false,
    doc: (doc) => doc.mechanism !== undefined || (doc.checks ?? []).some((c) => c.moves !== undefined || c.pushes !== undefined),
  },
  {
    feature: "shell-corners",
    after: "0.0.19",
    what: "sharp shell corners (.shell(t, { corners: \"sharp\" }))",
    uses: (n) => n.op === "shell" && n.corners !== undefined,
  },
  {
    feature: "inset-past-axis",
    after: "0.0.19",
    what: "a revolved inset whose outline reaches past the axis (revolve(section, { wall }))",
    uses: (n) => {
      const profile = (n as { op: string; profile?: unknown }).profile;
      if (n.op !== "revolve" || !Array.isArray(profile) || profile.length !== 1) return false;
      const entry = profile[0] as { inset?: unknown };
      return Array.isArray(entry?.inset) && entry.inset.some((e) => (Array.isArray(e) ? e[0] : (e as { at?: P2 })?.at?.[0] ?? 0) < 0);
    },
  },
  {
    feature: "query-not",
    after: "0.0.9",
    what: "not in an edge query ({ dihedral: \"convex\", not: { parallel: \"z\" } })",
    uses: (n) => JSON.stringify(n.selector ?? null).includes('"not":'),
  },
  {
    feature: "part-brief",
    after: "0.0.9",
    what: "a brief carried in the part (brief({ envelope, budgetCm3, ... }))",
    uses: () => false,
    doc: (doc) => doc.brief !== undefined,
  },
  {
    feature: "overhang-angle",
    after: "0.0.37",
    what: "the overhang angle a brief states (brief({ overhangFromBedDeg }))",
    uses: () => false,
    doc: (doc) => doc.brief?.overhangFromBedDeg !== undefined,
  },
  {
    feature: "stated-asymmetry",
    after: "0.0.48",
    what: "the user's reason an unmirrored pair is meant (brief({ asymmetric }))",
    uses: () => false,
    doc: (doc) => doc.brief?.asymmetric !== undefined,
  },
  {
    feature: "reference-bodies",
    after: "0.0.9",
    what: "reference bodies (.reference())",
    uses: (n) => n.op === "bodies" && Array.isArray(n.bodies) && n.bodies.some((b) => (b as GraphNode)?.reference === true),
  },
  {
    feature: "bridge-holes",
    after: "0.0.37",
    what: "steps over the holes in a ceiling (.bridgeHoles())",
    uses: (n) => n.op === "bridge_holes",
  },
  {
    feature: "teardrop-holes",
    after: "0.0.37",
    what: "pointed roofs over holes on their side (.teardropHoles())",
    uses: (n) => n.op === "teardrop_holes",
  },
  {
    feature: "teardrop-holes-on",
    after: "0.0.55",
    what: "pointed roofs over only the holes a tag names (.teardropHoles({ on }))",
    uses: (n) => n.op === "teardrop_holes" && n.on !== undefined,
  },
  {
    feature: "bridge-holes-on",
    after: "0.0.55",
    what: "steps over only the holes a tag names (.bridgeHoles({ on }))",
    uses: (n) => n.op === "bridge_holes" && n.on !== undefined,
  },
  {
    feature: "split-at",
    after: "0.0.37",
    what: "a shape split for the printer (.splitAt(), .pieces())",
    uses: (n) => n.op === "split_at" || n.op === "piece",
  },
  {
    feature: "anchors",
    after: "0.0.55",
    what: "frames the bodies name (.anchor(name, frame)), measured on the built part",
    uses: () => false,
    doc: (doc) => (doc.anchors?.length ?? 0) > 0,
  },
  {
    feature: "chamfer-legs",
    after: "0.0.37",
    what: "a chamfer with two legs (.chamfer(1.2, { face: \"-z\", other: 0.4 }))",
    uses: (n) => n.op === "chamfer" && n.unequal !== undefined,
  },
  {
    feature: "print-orientation",
    after: "0.0.9",
    what: "a body's print orientation (.printedUp())",
    uses: (n) => n.op === "bodies" && Array.isArray(n.bodies) && n.bodies.some((b) => (b as GraphNode)?.printed_up !== undefined),
  },
  {
    feature: "printed-together",
    after: "0.0.59",
    what: "bodies printed together as one object (printedTogether({ base, logo }))",
    uses: (n) => n.op === "bodies" && Array.isArray(n.bodies) && n.bodies.some((b) => (b as GraphNode)?.printed_together !== undefined),
  },
  {
    feature: "body-process",
    after: "0.0.24",
    what: "bodies made another way or bought (.made(sheet(18)), .bought())",
    uses: (n) =>
      n.op === "bodies" && Array.isArray(n.bodies) && n.bodies.some((b) => (b as GraphNode)?.made !== undefined || (b as GraphNode)?.bought !== undefined),
  },
  {
    feature: "section-curves",
    after: "0.0.6",
    what: "sections with rounded corners, arcs or splines",
    uses: (n) =>
      sectionEntriesOf(n).some(
        (e) => !isPair(e) && !!e && typeof e === "object" && !("fit" in e) && !("inset" in e),
      ),
  },
  { feature: "fitted-sections", after: "0.0.6", what: "fitted sections ({ fit })", uses: (n) => entryHas(n, "fit") },
  { feature: "inset-sections", after: "0.0.6", what: "inset sections (inset(outline, d))", uses: (n) => entryHas(n, "inset") },
  {
    feature: "expect-range",
    after: "0.0.9",
    what: "ranged expectations (.expect({ atLeast, atMost }))",
    uses: (n) => {
      const expect = (n as { expect?: { atLeast?: number; atMost?: number } }).expect;
      return expect !== undefined && (expect.atLeast !== undefined || expect.atMost !== undefined);
    },
  },
  {
    feature: "sweep-spline",
    after: "0.0.6",
    what: "sweeps and pipes along a spline",
    uses: (n) => n.op === "sweep" && Array.isArray(n.spline) && n.spline.length > 0,
  },
  {
    feature: "loft-point",
    after: "0.0.6",
    what: "lofts that close onto a point",
    uses: (n) => n.op === "loft" && Array.isArray(n.sections) && n.sections.some((s) => (s as GraphNode)?.point != null),
  },
  { feature: "bspline-knots", after: "0.0.6", what: "B-spline sections with their own knot vector", uses: (n) => entryHas(n, "knots") },
  {
    feature: "held-curves",
    after: "0.0.6",
    what: "section curves drawn from a function, with a stated bound",
    uses: (n) => entryHas(n, "within"),
  },
  { feature: "loft-wall", after: "0.0.6", what: "lofts with a wall (loft(sections, { wall }))", uses: (n) => n.op === "loft" && n.wall != null },
  {
    feature: "surfaces",
    after: "0.0.6",
    what: "surface modelling (surfaceLoft, stitchSurfaces, trim, thicken and the rest)",
    uses: (n) =>
      SURFACE_OPS.includes(n.op as string) ||
      (!!n.selector && typeof n.selector === "object" && (n.selector as GraphNode).role === "boundary"),
  },
];

const SURFACE_OPS = [
  "surface_extrude",
  "surface_revolve",
  "surface_loft",
  "surface_sweep",
  "patch",
  "stitch",
  "trim",
  "thicken",
  "offset_surface",
];

function stamped(doc: Doc): Doc {
  // A brief belongs to the run that declared it, and `build` is the end of
  // that run: taking it here is what keeps one script's brief off the next.
  const brief = declaredBrief;
  declaredBrief = undefined;
  const withBrief = brief ? { ...doc, brief } : doc;
  const requires = GRAPH_FEATURES.filter((f) => withBrief.nodes.some(f.uses) || f.doc?.(withBrief)).map(({ feature, after, what }) => ({
    feature,
    after,
    what,
  }));
  return requires.length ? { ...withBrief, requires } : withBrief;
}

/**
 * The tags a print trick's `on` names, as a list, or undefined for every
 * hole; refuses an option the trick does not take, an empty `on` and a tag
 * that is not a name.
 */
function printTrickTags(trick: string, options: unknown, keys: string[], verb: string): string[] | undefined {
  const example = `.${trick}({ on: "axle_bore" })`;
  if (!isObject(options)) throw new Error(`${trick} takes an options object, { ${keys.join(", ")} }: ${example}`);
  const negated = ["except", "not", "skip", "exclude", "keep"].find((key) => key in options);
  if (negated) {
    throw new Error(
      `${trick} has no ${negated}: name the holes to ${verb} instead, by the tags on their cutters, ${example}; every hole on does not name is left as drawn`,
    );
  }
  const unknown = unknownKeys(options as Record<string, unknown>, keys, (key, value) =>
    ["tag", "tags", "only", "hole", "holes", "names", "features"].includes(key) ? spelled("on", value) : undefined,
  );
  if (unknown) throw new Error(`${trick}'s options ${unknown}; it takes ${list(keys.map((k) => `\`${k}\``))}`);
  if (!("on" in options)) return undefined;
  const on = (options as { on?: unknown }).on;
  if (on === undefined) {
    throw new Error(
      `${trick}'s on is undefined, which would ${verb} every hole: a tag read from a key that is not there? Name the tags on the cutters of the holes to ${verb}, ${example}, or leave on out to ${verb} every hole`,
    );
  }
  const tags = Array.isArray(on) ? on : [on];
  if (tags.length === 0 || !tags.every((tag) => typeof tag === "string" && tag.length > 0)) {
    throw new Error(
      `${trick}'s on names the tags on the cutters of the holes to ${verb}: ${example}, or a list of them; leave it off to ${verb} every hole. Got ${describeArgument(on)}`,
    );
  }
  return [...new Set(tags as string[])];
}

/** Steps cut for one way up are overhangs printed another. */
function refuseSteppedAnotherWay(shape: Shape, who: string, why: string): void {
  const stepped = shape.steppedUpDirection;
  const printed = shape.printedUpDirection ?? [0, 0, 1];
  if (stepped && stepped.some((n, axis) => Math.abs(n - printed[axis]) > 1e-9)) {
    throw new Error(
      `${who} has .${shape.steppedByName}({ up }) for one way up, and ${why}; leave up off ${shape.steppedByName} and it follows .printedUp()`,
    );
  }
}

/** An axis that points up on the printer; see {@link Shape.printedUp}. */
export type PrintAxis = "+x" | "x" | "-x" | "+y" | "y" | "-y" | "+z" | "z" | "-z";

/**
 * What a script may return: one shape, or an object naming each body of a
 * part that stays in several — `return { base, lid }` — where two keys are
 * not bodies: `checks`, a list of {@link Check}s, and `mechanism`, a
 * {@link Mechanism}.
 */
export type Part = Shape | Record<string, Shape | Check[] | Mechanism>;

/**
 * One rule the built part must hold, written as `checks: [...]` beside the
 * bodies. Judged on every build and reported first: a verdict, then each
 * failure, measured and located.
 *
 * - Before modelling, write the request's numbers as checks — size, holes,
 *   where features sit — so the verdict says the part is what was asked.
 * - One head key per check: `size`, `holes`, `feature`, `clear`,
 *   `interferes`, `touching`, `turns`, `slides`, `moves`, `pushes`, `wall`,
 *   `standsOn`, `bodies`, `watertight`, `sameInEvery`; the rest qualify it.
 *   Held to 0.01 mm.
 * - evaluate_part reports a failure; export_part and save_project refuse
 *   without `allow_failing: "<reason>"`.
 *
 * @example
 *     // "80 × 50 × 6, four Ø6 holes 10 mm in, a 10 × 8 notch on a long edge"
 *     const at = [[-30, -15], [30, -15], [-30, 15], [30, 15]];
 *     const notch = box(10, 10, 10).at(0, 22, 0).tag("notch");
 *     let plate = box(80, 50, 6).cut(notch);
 *     for (const [x, y] of at) plate = plate.cut(cylinder(3, 10).at(x, y, 0));
 *     return { plate, checks: [
 *       { size: { is: [80, 50, 6] } },
 *       { holes: { diameter: 6, through: true, at } },
 *       { feature: { tag: "notch", size: [10, 8, 6], center: [0, 21, 0] } },
 *     ] };
 *
 * @remarks
 * A check makes the verdict say the part is what was asked, not just that it
 * prints. A request's numbers are the commonest thing a model gets wrong
 * while every other verdict passes: a Ø6 read as a radius, a notch on the
 * short edge (research_notes/hands-on/h2h). A hole is found by its circular rims —
 * the closed circles `role: "hole"` selects — so rims of one diameter on one
 * axis line are one hole, and a hole whose ends both leave through slanted
 * or curved faces has no rim to find. `through` tests just past each
 * outermost rim, near the wall, so a counterbore reads as a blind hole above
 * a through one. `feature` reads `tag_extents`: the faces carrying the tag in
 * the finished part, which for a cutter are the walls it cut.
 *
 * A catch is designed to a depth and a seat is an area, so `deeperThan` and
 * `contactAtLeast` are the qualifiers to reach for there: `atLeast` on
 * `interferes` is a shared volume, which 0.002 mm³ along a coin's rim
 * satisfies at a bite of two microns (docs/COIN_HOLDER_REVIEW.md §2.3).
 * Checks are a key of the returned object rather than new globals, so
 * `assert`, `check` and `clear` stay free for a part's own names. The one
 * thing lost is a body named
 * `checks`, refused in a sentence. The kernel already measures every pair
 * and the snapshot already carries size, bed contact, piece count and
 * watertightness; only `wall` costs anything, the thickness sweep at the
 * check's own threshold. docs/COIN_HOLDER_REVIEW.md B2 is why a check lives
 * in the part: a check in a throwaway script is one that stops being re-run.
 */
export interface Check {
  /** The two never touch, by `atLeast` mm. */
  clear?: [string, string];
  /** The two overlap: a catch. */
  interferes?: [string, string];
  /** The two touch: no gap, no overlap. */
  touching?: [string, string];
  turns?: TurnCheck;
  slides?: SlideCheck;
  /** For a motion: bodies to clear; default all. */
  clearOf?: string | string[];
  /** For a motion: the body to bite into. */
  catches?: string;
  /** Over the {@link Mechanism}, these bodies or "all" stay `atLeast` clear. */
  moves?: "all" | string[];
  /** Over the {@link Mechanism}, the two stay `within` mm of contact. */
  pushes?: [string, string];
  /** For `pushes`, mm of gap or overlap. */
  within?: number;
  /** Nothing is thinner than `min` mm. */
  wall?: { min: number };
  /** The part is `is` [x, y, z] mm, or fits in `max`. */
  size?: { is?: number[]; max?: number[] };
  /** Round holes of Ø`diameter` along `axis` (default z): `count`, `through`, one per `at` [x, y]. */
  holes?: { diameter: number; count?: number; through?: boolean; at?: number[][]; axis?: "x" | "y" | "z" };
  /** The faces tagged `tag` span `size` centred at `center`; tag the cutter. */
  feature?: { tag: string; size?: number[]; center?: number[] };
  /** This fraction of the footprint is on the bed, 0 to 1. */
  standsOn?: { atLeast: number };
  /** This many free-standing pieces. */
  bodies?: number;
  /** The mesh closes; `true` only. */
  watertight?: true;
  /** One shape in every variant, wherever it stands. */
  sameInEvery?: string | string[];
  /** For `sameInEvery`: and in one place. */
  inPlace?: true;
  /** For `clear` the least gap, mm; for `interferes` least shared mm³. */
  atLeast?: number;
  /** For `interferes`, `catches`: least overlap depth, mm. */
  deeperThan?: number;
  /** For `touching`: least shared surface, mm²; a graze is 0. */
  contactAtLeast?: number;
  /** For `touching`: least gap beside the contact, mm. */
  gapAtLeast?: number;
  /** And the most. */
  gapAtMost?: number;
  /** For `wall`: tags left out, or `"feather"`/`"edge"`. */
  ignore?: string[];
  /** For `wall`: only material on these tags. */
  on?: string[];
  /** Echoed on failure. */
  why?: string;
}

/**
 * A body turned about an axis, for a `turns` check: a print-in-place hinge
 * proven clear at every angle of its swing on the exact solids.
 *
 * - `about` is the axis, `at` a point on it (the pin); right-handed, the
 *   sign `.rotate("x", d)` gives, 0° as drawn, at most one revolution.
 * - Draw the hinge open and flat, the pin of one body through the other's
 *   knuckles with a 0.4 mm gap, and let the check fold it; never draw the
 *   lid shut and `.printedUp()` it.
 * - A lid is two checks: `clearOf` up to where the latch bites, `catches`
 *   with `deeperThan` over the last degrees.
 * - The reply's `checks.motions` has the least clearance and its pose, or
 *   where the bodies first meet.
 *
 * @example
 *     // a box with a lid on a print-in-place hinge, drawn open and flat
 *     const AY = -28;                              // the hinge axis
 *     const AZ = 10.2;
 *     const base = box(60, 40, 10).at(0, 0, 5).cut(box(56, 36, 9).at(0, 0, 6))
 *       .union(cylinder(4, 20).rotate("y", 90).at(0, AY, AZ).cut(cylinder(1.9, 22).rotate("y", 90).at(0, AY, AZ)));
 *     const lid = box(60, 40, 10).at(0, -56, 5).cut(box(56, 36, 9).at(0, -56, 6))
 *       .union(cylinder(4, 18).rotate("y", 90).at(-19.5, AY, AZ), cylinder(4, 18).rotate("y", 90).at(19.5, AY, AZ))
 *       .union(cylinder(1.5, 58).rotate("y", 90).at(0, AY, AZ));
 *     return { base, lid, checks: [
 *       { turns: { body: "lid", about: "x", at: [0, AY, AZ], degrees: [0, -180] }, clearOf: ["base"], atLeast: 0.3 },
 *     ] };
 */
export interface TurnCheck {
  /** The named body that turns. */
  body: string;
  /** The axis: `"x"`, `"-y"`, `"+z"`, a direction `[x, y, z]`, or a frame, a hinge an anchor names: its z through its origin. */
  about: PrintAxis | [number, number, number] | Frame;
  /** A point the axis passes through, mm; left out when `about` is a frame. */
  at?: [number, number, number];
  /** From and to, degrees, in the order the motion runs; 0 is as drawn. */
  degrees: [number, number];
}

/**
 * A body slid along a direction, for a `slides` check: a drawer in its
 * frame, a phone into its sleeve, checked over the whole travel.
 *
 * - `along` is the direction, `mm` the travel from the body as drawn (0).
 * - A `.reference()` body may be the one that slides: "does the phone go
 *   in" is `slides: { body: "phone", ... }, clearOf: ["sleeve"]`.
 * - The reply's `checks.motions` carries the least clearance and where it
 *   is, or where the bodies first meet.
 *
 * @example
 *     const frame = box(60, 80, 40).at(0, 0, 20).cut(box(50, 82, 30).at(0, 0, 20));
 *     const drawer = box(49.4, 70, 29.4).at(0, 0, 20).cut(box(45, 66, 26).at(0, 0, 22));
 *     return { frame, drawer, checks: [
 *       { slides: { body: "drawer", along: "y", mm: [0, 60] }, clearOf: ["frame"], atLeast: 0.25 },
 *     ] };
 */
export interface SlideCheck {
  /** The named body that slides. */
  body: string;
  /** The direction: `"x"`, `"-y"`, `"+z"`, `[x, y, z]`, or a frame, a rail an anchor names: along its z. */
  along: PrintAxis | [number, number, number] | Frame;
  /** From and to, mm along `along`, in the order the motion runs; 0 is as drawn. */
  mm: [number, number];
}

/**
 * Bodies that move together on one drive, as `mechanism: {...}` beside the
 * bodies: a lever pushing a slider, a rack and its pinion. One slider plays it
 * in the chat.
 *
 * - `drive: [from, to]` is the one input, default [0, 1].
 * - Each other key is a moving body: `turns: { about, at, degrees }` or
 *   `slides: { along, mm }`, as in a turns/slides check without `body`.
 * - A law is `[from, to]`, straight in the drive, or a function `t => value`.
 * - `on: "b"` beside a joint moves the body on b; `{ on: "b" }` alone rides b.
 *   0 is the body as drawn.
 * - Check it with `{ moves: "all", atLeast }` and `{ pushes: [a, b], within }`.
 *
 * @example
 *     // a lever on a pin pushes a slider along x as it drops 18°
 *     const PIN = [0, 0, 40];
 *     const base = box(90, 30, 4).at(0, 0, 2);
 *     const lever = box(6, 10, 30).at(0, 0, 25);
 *     const slider = box(20, 10, 8).at(13.1, 0, 14);
 *     // how far the lever's lower corner, 3 mm right of the pin and 30 below, has moved in x
 *     const push = (t) => {
 *       const a = (18 * t * Math.PI) / 180;
 *       return 30 * Math.sin(a) + 3 * (Math.cos(a) - 1);
 *     };
 *     return { base, lever, slider,
 *       mechanism: {
 *         lever: { turns: { about: "y", at: PIN, degrees: [0, -18] } },
 *         slider: { slides: { along: "x", mm: push } },
 *       },
 *       checks: [{ moves: "all", atLeast: 0.3 }, { pushes: ["lever", "slider"], within: 0.15 }] };
 *
 * @remarks
 * No mate solver: a part is drawn as it prints, and a mechanism says how its
 * bodies move from there, as `turns` and `slides` checks do for one body. A
 * range is a ratio, which is what a gear pair or a rack is. A function is
 * sampled into straight pieces within 0.005 of it, in the script, so the
 * kernel certifies the motion it is given rather than one it guesses; the
 * reply says how many knots each law became. Clearance says nothing about
 * jamming.
 */
export interface Mechanism {
  /** The drive's range, which every law reads; default [0, 1]. */
  drive?: [number, number];
  [body: string]: Joint | [number, number] | undefined;
}

/** How one body of a {@link Mechanism} moves with the drive. */
export interface Joint {
  /** A turn about an axis through `at`, `degrees` from as drawn. */
  turns?: { about: PrintAxis | [number, number, number] | Frame; at?: [number, number, number]; degrees: Law };
  /** A slide along a direction, `mm` from as drawn; a frame slides along its z. */
  slides?: { along: PrintAxis | [number, number, number] | Frame; mm: Law };
  /** The body this one is carried by: its joint moves with that body's. */
  on?: string;
}

/** A joint's value against the drive: from and to, straight, or a function of the drive. */
export type Law = [number, number] | ((t: number) => number);

/** @internal A {@link Mechanism} as the graph carries it: every law as knots. */
export interface GraphMechanism {
  drive: [number, number];
  joints: GraphJoint[];
}

/** @internal One joint, its law as `[t, value]` knots, straight between them. */
export interface GraphJoint {
  body: string;
  turns?: { about: PrintAxis | [number, number, number]; at: [number, number, number] };
  slides?: { along: PrintAxis | [number, number, number] };
  on?: string;
  knots?: [number, number][];
}

const JOINT_KEYS = ["turns", "slides", "on"];
const JOINT_SYNONYMS: Record<string, string> = {
  turn: "turns",
  rotate: "turns",
  rotates: "turns",
  hinge: "turns",
  swings: "turns",
  slide: "slides",
  translate: "slides",
  translates: "slides",
  moves: "slides",
  parent: "on",
  rides: "on",
  follows: "on",
  with: "on",
  attached: "on",
};
const DRIVE_SYNONYMS = ["input", "range", "t", "travel"];

/** How close a sampled law stays to its function, in degrees or mm. */
const LAW_TOLERANCE = 0.005;
/** The most straight pieces one law becomes. */
const LAW_PIECES = 1024;

/** The `mechanism` of a returned object, validated and sampled, or `undefined` when there is none. */
function mechanismOf(root: Record<string, unknown>, bodies: string[]): GraphMechanism | undefined {
  if (!("mechanism" in root)) return undefined;
  const declared = root.mechanism;
  const form = 'mechanism: { lever: { turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] } } }';
  if (declared instanceof Shape) {
    throw new Error('a body cannot be named "mechanism": that key says how the bodies move (read_docs dsl, Mechanism); rename the body');
  }
  if (!isObject(declared)) throw new Error(`mechanism is ${describe(declared)}, not an object naming each moving body: ${form}`);
  let drive: [number, number] = [0, 1];
  const joints: GraphJoint[] = [];
  const read: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(declared)) {
    if (key === "drive") {
      if (!Array.isArray(value) || value.length !== 2 || !value.every((v) => typeof v === "number" && Number.isFinite(v)) || !(value[0] < value[1])) {
        throw new Error(`mechanism.drive is the drive's range, low to high, such as [0, 1] or [0, 28], not ${render(value)}`);
      }
      drive = value as [number, number];
      continue;
    }
    if (DRIVE_SYNONYMS.includes(normalize(key))) throw new Error(`mechanism has no key "${key}"; the drive's range is drive: ${render(value)}`);
    if (!bodies.includes(key)) {
      throw new Error(`mechanism names a body "${key}" the returned object does not have; its bodies are ${list(bodies.map((n) => `"${n}"`))}`);
    }
    const joint = motionsThroughFrames(value, `mechanism.${key}`);
    read[key] = joint;
    joints.push(jointOf(key, joint, bodies));
  }
  if (joints.length === 0) throw new Error(`mechanism moves no body; name each one that moves and how: ${form}`);
  return { drive, joints: joints.map((joint) => sampled(joint, read[joint.body] as Record<string, unknown>, drive)) };
}

/** One body's joint, its keys and shape checked; laws still as written until {@link sampled}. */
function jointOf(body: string, value: unknown, bodies: string[]): GraphJoint {
  const at = `mechanism.${body}`;
  const turnForm = 'turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] }';
  const slideForm = 'slides: { along: "x", mm: [0, 12] }';
  if (!isObject(value) || value instanceof Shape) {
    throw new Error(`${at} is ${describe(value)}, not a joint such as { ${turnForm} } or { on: "lift" }`);
  }
  const named = unknownKeys(value, JOINT_KEYS, (key, v) => {
    const synonym = JOINT_SYNONYMS[normalize(key)];
    return synonym === undefined ? undefined : spelled(synonym, v);
  });
  if (named) throw new Error(`${at} ${named}; a joint's keys are ${list(JOINT_KEYS)}`);
  if (value.turns !== undefined && value.slides !== undefined) {
    throw new Error(`${at} both turns and slides; a joint is one of them — carry a second motion on another body with on`);
  }
  if (value.on !== undefined && (typeof value.on !== "string" || !bodies.includes(value.on) || value.on === body)) {
    throw new Error(`${at}.on names the body that carries this one, another of ${list(bodies.filter((n) => n !== body).map((n) => `"${n}"`))}, not ${render(value.on)}`);
  }
  if (value.turns === undefined && value.slides === undefined && value.on === undefined) {
    throw new Error(`${at} says nothing about how it moves; give it ${turnForm}, ${slideForm}, or on: "<the body that carries it>"`);
  }
  const isNumbers = (v: unknown, n: number) => Array.isArray(v) && v.length === n && v.every((x) => typeof x === "number" && Number.isFinite(x));
  const isDirection = (v: unknown) => (typeof v === "string" && v.length > 0) || isNumbers(v, 3);
  const isLaw = (v: unknown) => typeof v === "function" || isNumbers(v, 2);
  const joint: GraphJoint = { body, ...(typeof value.on === "string" && { on: value.on }) };
  if (value.turns !== undefined) {
    const turn = value.turns;
    if (!isObject(turn) || !isDirection(turn.about) || !isNumbers(turn.at, 3) || !isLaw(turn.degrees)) {
      throw new Error(`${at}.turns is ${turnForm}: an axis, a point on it, and degrees as [from, to] or a function of the drive, not ${render(turn)}`);
    }
    joint.turns = { about: turn.about as PrintAxis, at: turn.at as [number, number, number] };
  }
  if (value.slides !== undefined) {
    const slide = value.slides;
    if (!isObject(slide) || !isDirection(slide.along) || !isLaw(slide.mm)) {
      throw new Error(`${at}.slides is ${slideForm}: a direction, and mm as [from, to] or a function of the drive, not ${render(slide)}`);
    }
    joint.slides = { along: slide.along as PrintAxis };
  }
  return joint;
}

/** A joint with its law as knots: a range is two, a function as many as stay within {@link LAW_TOLERANCE} of it. */
function sampled(joint: GraphJoint, written: Record<string, unknown>, drive: [number, number]): GraphJoint {
  const motion = (written.turns ?? written.slides) as Record<string, unknown> | undefined;
  if (motion === undefined) return joint;
  const law = (motion.degrees ?? motion.mm) as Law;
  const unit = written.turns !== undefined ? "degrees" : "mm";
  const knots = knotsOf(law, drive, `mechanism.${joint.body}.${written.turns !== undefined ? "turns.degrees" : "slides.mm"}`, unit);
  if (knots.every(([, v]) => v === knots[0][1])) {
    throw new Error(
      `mechanism.${joint.body} never moves: its law is ${knots[0][1]} ${unit} all along the drive; ` +
        `a body that only rides another is { on: "<that body>" }, and one that stays still is left out of the mechanism`,
    );
  }
  return { ...joint, knots };
}

/** A law as `[t, value]` knots over the drive, straight between them. */
function knotsOf(law: Law, drive: [number, number], at: string, unit = "mm"): [number, number][] {
  if (typeof law !== "function") return [[drive[0], law[0]], [drive[1], law[1]]];
  const value = (t: number) => {
    const v = law(t);
    if (typeof v !== "number" || !Number.isFinite(v)) {
      throw new Error(`${at} gave ${typeof v === "number" ? String(v) : render(v)} at drive ${t}; a law is a function of the drive that returns ${unit}, a finite number`);
    }
    return v;
  };
  const knots: [number, number][] = [];
  const straight = (t0: number, v0: number, t1: number, v1: number, depth: number) => {
    // Three points inside each piece, so a bump between two knots is not missed.
    const inside = [0.25, 0.5, 0.75].map((f) => {
      const t = t0 + (t1 - t0) * f;
      return { t, off: Math.abs(value(t) - (v0 + (v1 - v0) * f)) };
    });
    if (depth < 20 && inside.some(({ off }) => off > LAW_TOLERANCE)) {
      const tm = (t0 + t1) / 2;
      const vm = value(tm);
      straight(t0, v0, tm, vm, depth + 1);
      straight(tm, vm, t1, v1, depth + 1);
      return;
    }
    if (knots.length > LAW_PIECES) {
      throw new Error(
        `${at} needs more than ${LAW_PIECES} straight pieces to stay within ${LAW_TOLERANCE} ${unit} of the function; ` +
          "smooth the law, or write it as [from, to] if it is a ratio",
      );
    }
    knots.push([t1, v1]);
  };
  const start = 16;
  let t0 = drive[0];
  let v0 = value(t0);
  knots.push([t0, v0]);
  for (let i = 1; i <= start; i++) {
    const t1 = drive[0] + ((drive[1] - drive[0]) * i) / start;
    const v1 = value(t1);
    straight(t0, v0, t1, v1, 0);
    t0 = t1;
    v0 = v1;
  }
  return knots;
}

/** The keys a check may carry, and the key an author might write for one. */
const CHECK_KEYS = ["clear", "interferes", "touching", "turns", "slides", "moves", "pushes", "wall", "size", "holes", "feature", "standsOn", "bodies", "watertight", "sameInEvery", "clearOf", "catches", "atLeast", "deeperThan", "contactAtLeast", "gapAtLeast", "gapAtMost", "within", "ignore", "on", "inPlace", "why"];
const CHECK_HEADS = CHECK_KEYS.slice(0, 15);
const CHECK_SYNONYMS: Record<string, string> = {
  turn: "turns",
  rotate: "turns",
  rotates: "turns",
  swing: "turns",
  swings: "turns",
  hinge: "turns",
  hinges: "turns",
  slide: "slides",
  translate: "slides",
  translates: "slides",
  moving: "moves",
  during: "moves",
  motion: "moves",
  push: "pushes",
  pushing: "pushes",
  drives: "pushes",
  contacts: "pushes",
  tolerance: "within",
  clears: "clearOf",
  avoids: "clearOf",
  against: "clearOf",
  latches: "catches",
  holds: "catches",
  snaps: "catches",
  depth: "deeperThan",
  depthmm: "deeperThan",
  deeper: "deeperThan",
  bite: "deeperThan",
  contact: "contactAtLeast",
  contactmm2: "contactAtLeast",
  clearance: "atLeast",
  clearancemm: "atLeast",
  gap: "atLeast",
  min: "atLeast",
  minimum: "atLeast",
  atmost: "atLeast",
  thickness: "wall",
  thin: "wall",
  wallthickness: "wall",
  interfere: "interferes",
  interference: "interferes",
  overlap: "interferes",
  overlaps: "interferes",
  touch: "touching",
  touches: "touching",
  envelope: "size",
  fits: "size",
  dimensions: "size",
  hole: "holes",
  bore: "holes",
  bores: "holes",
  tag: "feature",
  tagextent: "feature",
  stands: "standsOn",
  footprint: "standsOn",
  bed: "standsOn",
  reason: "why",
  because: "why",
  except: "ignore",
  only: "on",
  same: "sameInEvery",
  sameineveryvariant: "sameInEvery",
  invariant: "sameInEvery",
};

/**
 * Why a check cannot be read, naming what to write instead, or `undefined`
 * when it can. The shape only — which bodies exist is checked by `build`,
 * and the numbers by the host (`Check::validate` in `parcad-core`).
 */
function checkShapeError(check: unknown, index: number): string | undefined {
  const at = `check ${index + 1}`;
  if (!isObject(check)) {
    return `${at} is ${Array.isArray(check) ? "an array" : `a ${typeof check}`}, not an object such as { clear: ["top", "stacks"], atLeast: 0.2 }`;
  }
  const named = unknownKeys(check, CHECK_KEYS, (key, value) => {
    const normal = key.replace(/[_\- ]/g, "").toLowerCase();
    const own = CHECK_KEYS.find((known) => known.toLowerCase() === normal);
    if (own !== undefined) return spelled(own, value);
    const synonym = CHECK_SYNONYMS[normal];
    return synonym === undefined ? undefined : spelled(synonym, value);
  });
  if (named) return `${at} ${named}. A check's keys are ${list(CHECK_KEYS)}.`;
  const heads = CHECK_HEADS.filter((key) => check[key] !== undefined);
  if (heads.length === 0) return `${at} names nothing to check; one of ${list(CHECK_HEADS)} says what it reads.`;
  if (heads.length > 1) return `${at} carries ${list(heads)} at once; a check reads one thing, so write one check per key.`;
  for (const key of ["clear", "interferes", "touching"]) {
    const pair = check[key];
    if (pair === undefined) continue;
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((name) => typeof name === "string")) {
      return `${at}: ${key} is a pair of body names, e.g. ${key}: ["top", "stacks"], not ${render(pair)}.`;
    }
  }
  const motion = motionShapeError(check, at);
  if (motion !== undefined) return motion;
  if (check.moves !== undefined && check.moves !== "all" && !(Array.isArray(check.moves) && check.moves.length > 0 && check.moves.every((name) => typeof name === "string"))) {
    return `${at}: moves is "all" or a list of the bodies to watch, e.g. moves: ["lever"], not ${render(check.moves)}.`;
  }
  if (check.pushes !== undefined) {
    const pair = check.pushes;
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((name) => typeof name === "string")) {
      return `${at}: pushes is the pair of bodies in contact, the one that pushes first, e.g. pushes: ["lever", "slider"], not ${render(pair)}.`;
    }
    if (typeof check.within !== "number" || !(check.within >= 0)) {
      return `${at}: a pushes check says how far the two may open apart or overlap: within: 0.15 (mm).`;
    }
  }
  const same = check.sameInEvery;
  if (same !== undefined && !(typeof same === "string" && same.trim()) && !(Array.isArray(same) && same.length > 0 && same.every((name) => typeof name === "string"))) {
    return `${at}: sameInEvery is a body name or a list of them, e.g. sameInEvery: ["motor"], not ${render(same)}.`;
  }
  if (check.inPlace !== undefined && (same === undefined || check.inPlace !== true)) {
    return `${at}: inPlace: true goes beside sameInEvery, for bodies that stand in the same place in every variant too.`;
  }
  return undefined;
}

/** Why a `turns` or `slides` check cannot be read, naming the shape to write. */
function motionShapeError(check: Record<string, unknown>, at: string): string | undefined {
  const turnForm = 'turns: { body: "lid", about: "x", at: [0, -28, 16.2], degrees: [0, -170] }';
  const slideForm = 'slides: { body: "drawer", along: "y", mm: [0, 60] }';
  const isNumbers = (v: unknown, n: number) => Array.isArray(v) && v.length === n && v.every((x) => typeof x === "number" && Number.isFinite(x));
  const isDirection = (v: unknown) => (typeof v === "string" && v.length > 0) || isNumbers(v, 3);
  for (const [key, form, direction, range, unit] of [
    ["turns", turnForm, "about", "degrees", "degrees"],
    ["slides", slideForm, "along", "mm", "mm"],
  ] as const) {
    const motion = check[key];
    if (motion === undefined) continue;
    if (!isObject(motion)) return `${at}: ${key} is an object naming the body and its motion — ${form} — not ${render(motion)}.`;
    const keys = key === "turns" ? ["body", "about", "at", "degrees"] : ["body", "along", "mm"];
    const unknown = Object.keys(motion).filter((k) => !keys.includes(k));
    if (unknown.length > 0) return `${at}: ${key} has no key ${list(unknown.map((k) => `"${k}"`))}; its keys are ${list(keys)} — ${form}.`;
    if (typeof motion.body !== "string" || !motion.body.trim()) return `${at}: ${key}.body is the name of the body that moves, as the returned object names it — ${form}.`;
    if (!isDirection(motion[direction])) return `${at}: ${key}.${direction} is an axis — "x", "-y", "+z" — or a direction [x, y, z], not ${render(motion[direction])}.`;
    if (key === "turns" && !isNumbers(motion.at, 3)) return `${at}: turns.at is a point on the axis, [x, y, z] in mm — where the pin is — not ${render(motion.at)}.`;
    if (!isNumbers(motion[range], 2)) return `${at}: ${key}.${range} is [from, to] in ${unit}, from the body as drawn at 0, not ${render(motion[range])}.`;
  }
  const clearOf = check.clearOf;
  if (clearOf !== undefined && typeof clearOf !== "string" && !(Array.isArray(clearOf) && clearOf.every((n) => typeof n === "string"))) {
    return `${at}: clearOf is a body name or a list of them, e.g. clearOf: ["base"], not ${render(clearOf)}.`;
  }
  if (check.catches !== undefined && typeof check.catches !== "string") {
    return `${at}: catches is the name of the one body the moving one must bite into, e.g. catches: "base", not ${render(check.catches)}.`;
  }
  return undefined;
}

/** The bodies a `sameInEvery` check names. */
function sameBodies(check: Record<string, unknown>): string[] {
  const same = check.sameInEvery;
  return typeof same === "string" ? [same] : Array.isArray(same) ? (same as string[]) : [];
}

/**
 * `checks` less its `sameInEvery` ones, which no single build can judge: they
 * go to the host beside the graph, with the variants they compare.
 */
function judgedInOneBuild(checks: Check[]): Check[] | undefined {
  const across = checks.filter((check) => check.sameInEvery !== undefined);
  if (across.length === 0) return checks;
  if (!declaredVariants) {
    throw new Error(
      `check ${checks.indexOf(across[0]) + 1}: sameInEvery compares the part's variants, and this part declares none; ` +
        "declare them beside its parameters, partParams({ width: 80 }, { variants: { small: { width: 50 } } }), or leave the check out",
    );
  }
  declaredVariants.same_in_every = across.flatMap((check) =>
    sameBodies(check as Record<string, unknown>).map((body) => ({ body, in_place: check.inPlace === true, ...(check.why !== undefined && { why: check.why }) })),
  );
  const rest = checks.filter((check) => check.sameInEvery === undefined);
  return rest.length ? rest : undefined;
}

/** Every body name a check refers to, for `build` to hold against the bodies returned. */
function bodiesNamedBy(check: Record<string, unknown>): string[] {
  const names: string[] = [];
  for (const key of ["clear", "interferes", "touching"]) {
    const pair = check[key];
    if (Array.isArray(pair)) names.push(...(pair as string[]));
  }
  for (const key of ["turns", "slides"]) {
    const motion = check[key];
    if (isObject(motion) && typeof motion.body === "string") names.push(motion.body);
  }
  if (typeof check.clearOf === "string") names.push(check.clearOf);
  if (Array.isArray(check.clearOf)) names.push(...(check.clearOf as string[]));
  if (typeof check.catches === "string") names.push(check.catches);
  if (Array.isArray(check.pushes)) names.push(...(check.pushes as string[]));
  if (Array.isArray(check.moves)) names.push(...(check.moves as string[]));
  names.push(...sameBodies(check));
  return names;
}

// The runners (engine.ts, tools/run.ts, script.rs) say the same thing when a
// script returns neither; not exported, because every export is a name every part sees.
/** @internal What `printedTogether` returns: bodies that go in the returned object under one object's name. */
export class PrintedTogether {
  constructor(readonly bodies: Record<string, Shape>) {}
}

/**
 * Bodies that print as one object in several colours, such as a keychain's
 * base and the colour layers on it: a 3MF gets one object whose parts keep
 * their places, each in its body's `.material({ color })`.
 *
 * - Return it under the object's name: `return { keychain: printedTogether({ base, logo }), lid }`;
 *   the bodies inside keep their own names for checks.
 * - Two or more printed bodies; a `.reference()`, `.made()` or `.bought()` body stays outside.
 * - Without it each body is an object of its own, which a slicer lays on the
 *   bed apart: right for a lid printed beside its box, wrong for colours
 *   stacked on a base.
 *
 * @example
 *     const base = box(40, 20, 3).at(0, 0, 1.5).material({ color: "#202020" });
 *     const stripe = box(30, 4, 0.6).at(0, 0, 3.3).material({ color: "#3cb043" });
 *     return { tag: printedTogether({ base, stripe }) };
 */
export function printedTogether(bodies: Record<string, Shape>): PrintedTogether {
  if (!isObject(bodies) || bodies instanceof Shape) {
    throw new Error(`printedTogether takes the bodies as an object naming each, as printedTogether({ base, logo }); got ${describeArgument(bodies)}`);
  }
  const entries = Object.entries(bodies);
  const notShape = entries.find(([, shape]) => !(shape instanceof Shape));
  if (notShape) {
    throw new Error(`printedTogether's body "${notShape[0]}" is not a shape (it is ${describe(notShape[1])}); every value in it must be one`);
  }
  if (entries.length < 2) {
    throw new Error("printedTogether is for two or more bodies printed as one object; return a lone body by itself: return { base }");
  }
  return new PrintedTogether(bodies);
}

/** A returned object's bodies by name, those inside a `printedTogether` one by one with the object they print in. */
function returnedBodies(object: Record<string, unknown>): { name: string; value: unknown; object?: string }[] {
  return Object.entries(object)
    .filter(([name]) => !PART_KEYS.includes(name))
    .flatMap(([name, value]) =>
      value instanceof PrintedTogether ? Object.entries(value.bodies).map(([inner, shape]) => ({ name: inner, value: shape as unknown, object: name })) : [{ name, value }],
    );
}

const RETURN_HINT =
  "the script must return a shape, or an object of named shapes for a part in several bodies.\n" +
  "End it with something like:  return body.cut(hole)   or   return { base, lid }";

/**
 * Flatten a shape, or an object of named bodies, into the JSON graph. A
 * script does not need it: returning the part is enough.
 *
 * @remarks
 * Nodes are memoised by identity, so a shape used in several places is one
 * node with several parents, evaluated once, even across bodies.
 */
export function build(
  root: Part,
  treatments?: TreatmentSource[],
  stacks?: (string | undefined)[],
): Doc {
  if (tracingHoles) throw new HolesTraced();
  if (askedVariant !== undefined && !declaredVariants) throw new Error(noVariants("this part", askedVariant));
  const nodes: Record<string, unknown>[] = [];
  const ids = new Map<Shape, number>();

  // A mark changes its shape in place, so it is on every use of that shape. A
  // cutter's material never reaches the part, so a marked shape may cut; only
  // a use that adds its material to another shape is refused.
  const inspected = new Set<Shape>();
  const refuseMarkedMaterial = (s: Shape): void => {
    for (const child of s.materialChildren) {
      if (inspected.has(child)) continue;
      inspected.add(child);
      if (child.referenceBody) {
        throw new Error(
          "a shape marked .reference() is built into another shape; a reference is measured against the part and " +
            "never part of it. Mark only the shape the returned object names, { stack: shape.reference() }, " +
            "or make room for it with a cut: holder.cut(stack.offset(0.2))",
        );
      }
      if (child.madeProcess || child.boughtName) {
        const mark = child.madeProcess ? ".made()" : ".bought()";
        throw new Error(
          `a shape marked ${mark} is built into another shape, where the mark would be lost. ` +
            `Mark only the shape the returned object names, or make room for it with a cut: holder.cut(magnet.offset(0.1))`,
        );
      }
      refuseMarkedMaterial(child);
    }
  };

  const visit = (s: Shape): number => {
    const seen = ids.get(s);
    if (seen !== undefined) return seen;

    // Children first, so their ids exist by the time this node is emitted.
    const kids = s.children.map(visit);
    const node = s.toNode(kids);
    if (s.tagName) node.tag = s.tagName;
    if (s.materialSpec) node.material = s.materialSpec;

    const id = nodes.length;
    nodes.push(node);
    ids.set(s, id);
    if (s.roundIndex !== undefined && roundPrimitives[s.roundIndex]) roundPrimitives[s.roundIndex].node = id;
    if (s.treatmentCall) treatments?.push({ node: id, ...s.treatmentCall });
    if (stacks) stacks[id] = s.createdAt;
    return id;
  };

  if (root instanceof Shape) {
    if (root.printedUpDirection) {
      throw new Error(
        "printedUp names how a body prints, and a part in one shape prints as drawn; to print it another way up, return it as a named body: return { part: shape.printedUp(\"-z\") }",
      );
    }
    if (root.referenceBody) {
      throw new Error(
        "the script returned only a reference; a reference is measured against the part, so return the part " +
          "beside it: return { holder, stack: stack.reference() }",
      );
    }
    if (root.madeProcess || root.boughtName) {
      throw new Error(
        `${root.madeProcess ? ".made()" : ".bought()"} names how a body is made, and a part in one shape is printed; ` +
          "return it as a named body: return { shelf: shape.made(sheet(18)) }",
      );
    }
    refuseSteppedAnotherWay(root, "the part", "a part in one shape prints as drawn");
    refuseMarkedMaterial(root);
    const rootId = visit(root);
    const anchors = Shape.graphAnchors(root);
    return stamped({ units: "mm", root: rootId, nodes, ...(anchors.length && { anchors }) });
  }

  if (Array.isArray(root)) {
    throw new Error(
      "the script returned an array; bodies need names, so return an object instead: " +
        "return { left, right }",
    );
  }
  if (typeof root !== "object" || root === null) throw new Error(RETURN_HINT);
  const entries = returnedBodies(root);
  const checks = checksOf(root);
  if (entries.length === 0) {
    throw new Error(
      checks === undefined
        ? "the script returned an empty object; return one shape, or name each body: return { base, lid }"
        : "the script returned checks and no bodies; name each body beside them: return { base, lid, checks }",
    );
  }
  const objectOf = new Map<string, string | undefined>();
  const bodies = entries.map(({ name, value: shape, object }) => {
    if (objectOf.has(name)) {
      const inside = object ?? objectOf.get(name);
      throw new Error(`two bodies are both named "${name}"${inside ? `, one inside printedTogether "${inside}"` : ""}; give each body its own name`);
    }
    objectOf.set(name, object);
    if (!(shape instanceof Shape)) {
      throw new Error(
        `body "${name}" is not a shape (it is ${describe(shape)}); every value in the returned object must be one, or a printedTogether({ … })`,
      );
    }
    if (!name.trim()) throw new Error("a body has an empty name; name each body: return { base, lid }");
    if (shape.referenceBody && shape.printedUpDirection) {
      throw new Error(
        `body "${name}" is a reference and has a print orientation; a reference is never printed, so leave .printedUp() off it`,
      );
    }
    if (object && (shape.referenceBody || shape.madeProcess || shape.boughtName)) {
      const what = shape.referenceBody ? "a reference" : shape.madeProcess ? "made another way" : "bought";
      throw new Error(`body "${name}" prints together in "${object}" but is ${what}; only printed bodies go in printedTogether, so return it beside the object`);
    }
    const marks = [shape.referenceBody && ".reference()", shape.madeProcess && ".made()", shape.boughtName && ".bought()"].filter(Boolean);
    if (marks.length > 1) {
      throw new Error(`body "${name}" is marked ${list(marks as string[])}; a body is either a reference, made, or bought, so keep the one it is`);
    }
    if ((shape.madeProcess || shape.boughtName) && shape.printedUpDirection) {
      throw new Error(
        `body "${name}" has a print orientation but is ${shape.madeProcess ? "made another way" : "bought"}; it is not printed, so leave .printedUp() off it`,
      );
    }
    refuseSteppedAnotherWay(shape, `body "${name}"`, shape.printedUpDirection ? "its .printedUp() says another" : "it prints as drawn");
    const made = shape.madeProcess;
    refuseMarkedMaterial(shape);
    return {
      name,
      child: visit(shape),
      ...(shape.referenceBody && { reference: true }),
      ...(shape.printedUpDirection && { printed_up: { x: shape.printedUpDirection[0], y: shape.printedUpDirection[1], z: shape.printedUpDirection[2] } }),
      ...(made && { made: { kind: made.kind, thickness_mm: made.thickness, ...(made.material !== undefined && { material: made.material }) } }),
      ...(shape.boughtName && { bought: shape.boughtName }),
      ...(object && { printed_together: object }),
    };
  });
  if (bodies.every((body) => body.reference)) {
    throw new Error(
      "every body is a reference; a reference is measured against the part, so at least one body must be the " +
        "part itself — leave .reference() off that one",
    );
  }
  const rootId = nodes.length;
  nodes.push({ op: "bodies", bodies });
  if (checks !== undefined) {
    const names = bodies.map((body) => body.name);
    checks.forEach((check, index) => {
      for (const name of bodiesNamedBy(check as Record<string, unknown>)) {
        if (!names.includes(name)) {
          throw new Error(
            `check ${index + 1} names a body "${name}" the returned object does not have; its bodies are ${list(names.map((n) => `"${n}"`))}`,
          );
        }
      }
    });
  }
  const judged = checks && judgedInOneBuild(checks);
  const mechanism = mechanismOf(root, bodies.map((body) => body.name));
  const overMechanism = (checks ?? []).findIndex((check) => check.moves !== undefined || check.pushes !== undefined);
  if (overMechanism >= 0 && mechanism === undefined) {
    throw new Error(
      `check ${overMechanism + 1} holds over a mechanism and the part has none; say how the bodies move beside them: ` +
        'mechanism: { lever: { turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] } } } (read_docs dsl, Mechanism)',
    );
  }
  const anchors = bodies.flatMap((body, index) => Shape.graphAnchors(entries[index].value as Shape, body.name));
  return stamped({ units: "mm", root: rootId, nodes, ...(judged && { checks: judged }), ...(mechanism && { mechanism }), ...(anchors.length && { anchors }) });
}

/** The `checks` list of a returned object, validated, or `undefined` when there is none. */
function checksOf(root: Record<string, unknown>): Check[] | undefined {
  if (!("checks" in root)) return undefined;
  const checks = root.checks;
  if (checks instanceof Shape) {
    throw new Error(
      'a body cannot be named "checks": that key holds the part\'s checks, a list of rules the build must hold (read_docs dsl, Check); rename the body',
    );
  }
  if (!Array.isArray(checks)) {
    throw new Error(
      `checks is ${describe(checks)}, not a list of checks such as [{ clear: ["top", "stacks"], atLeast: 0.2 }] (read_docs dsl, Check)`,
    );
  }
  const read = checks.map((check, index) => motionsThroughFrames(check, `check ${index + 1}`));
  read.forEach((check, index) => {
    const error = checkShapeError(check, index);
    if (error !== undefined) throw new Error(error);
  });
  return read as Check[];
}

/**
 * `turns` and `slides` given a frame for their axis, a hinge or a rail an
 * anchor names, as the graph takes them: a turn about the frame's z through
 * its origin, a slide along its z.
 */
function motionsThroughFrames(holder: unknown, where: string): unknown {
  if (!isObject(holder) || holder instanceof Shape) return holder;
  const read: Record<string, unknown> = { ...holder };
  const turns = holder.turns;
  if (isObject(turns) && turns.about instanceof Frame) {
    if (turns.at !== undefined) {
      throw new Error(`${where}: turns.about is a frame, which is its own axis and point, its z through its origin; leave at out, or give about as a direction.`);
    }
    read.turns = { ...turns, about: directionWord(turns.about.z), at: [...turns.about.origin] };
  }
  const slides = holder.slides;
  if (isObject(slides) && slides.along instanceof Frame) read.slides = { ...slides, along: directionWord(slides.along.z) };
  return read;
}

/** A direction as the axis word it is, within rounding, so a check reads "about x", or else its numbers. */
function directionWord(v: V3): PrintAxis | [number, number, number] {
  const words: [PrintAxis, V3][] = [["x", [1, 0, 0]], ["-x", [-1, 0, 0]], ["y", [0, 1, 0]], ["-y", [0, -1, 0]], ["z", [0, 0, 1]], ["-z", [0, 0, -1]]];
  return words.find(([, axis]) => axis.every((c, i) => Math.abs(c - v[i]) < 1e-9))?.[0] ?? [v[0], v[1], v[2]];
}

function describe(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "an array";
  return typeof value === "object" ? "a plain object" : `a ${typeof value}`;
}
