import { isObject, list, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { type Brief } from "./brief";
import { bodiesNamedBy, checkShapeError, judgedInOneBuild, mechanismOf, type Check, type GraphMechanism, type Part } from "./checks";
import { frameToAst, selectorHasSymbolicFrame, serializeFrameRef, type VisitShape } from "./frame-ref";
import { Frame, symbolicRefOf } from "./frames";
import { HolesTraced } from "./holes";
import { noVariants } from "./imports";
import { PART_KEYS } from "./modules";
import { isPair, type P2 } from "./section";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { type V3 } from "./text-layout";
import { type TreatmentSource, type Vec3 } from "./types";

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

function usesSelectorV2(value: unknown, isVertex = false): boolean {
  if (!isObject(value)) return false;
  if ("op" in value || "faces" in value) return true;
  if ("facing" in value || "any" in value || "in" in value || "band" in value || "nearest" in value) return true;
  if (isVertex && "not" in value) return true;
  if ("parallel" in value && !["x", "y", "z"].includes(String(value.parallel))) return true;
  if (isObject(value.not) && usesSelectorV2(value.not, isVertex)) return true;
  return false;
}

function hasRangedExpect(expect: unknown): boolean {
  if (!isObject(expect)) return false;
  return expect.atLeast !== undefined || expect.atMost !== undefined;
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
    feature: "accepted-supports",
    after: "0.0.67",
    what: "the user's word that they print with supports (brief({ supports }))",
    uses: () => false,
    doc: (doc) => doc.brief?.supports !== undefined,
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
    feature: "split-seam",
    after: "0.0.75",
    what: "a cut along a seam that locks (.splitAt(0, { up: \"x\", seam: \"puzzle\" }))",
    uses: (n) => n.op === "split_at" && n.seam !== undefined,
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
    uses: (n) =>
      hasRangedExpect(n.expect) ||
      hasRangedExpect((n.open as GraphNode | undefined)?.expect) ||
      hasRangedExpect((n.selector as GraphNode | undefined)?.expectFaces),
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
  {
    feature: "selector-v2",
    after: "0.0.62",
    what: "v2 selectors (facing, any, in frame, band, nearest, vector directions, face-to-edge traversal)",
    uses: (n) =>
      usesSelectorV2(n.selector, false) ||
      usesSelectorV2(n.vertices, true) ||
      usesSelectorV2((n.open as GraphNode | undefined)?.selector, false),
  },
  {
    feature: "face-selectors",
    after: "0.0.62",
    what: "first-class face selectors (.faces(...), .faces(...).edges(...))",
    uses: (n) =>
      (n.op === "shell" && n.open !== undefined) ||
      (isObject(n.selector) && "faces" in n.selector),
  },
  {
    feature: "shell-open-faces",
    after: "0.0.62",
    what: "open-face shelling (.shell(t, { open }))",
    uses: (n) => n.op === "shell" && n.open !== undefined,
  },
  {
    feature: "hole-sections",
    after: "0.0.77",
    what: "a check of a hole that is not round, or of the bar that goes in (holes: { across, bar })",
    uses: () => false,
    doc: (doc) => (doc.checks ?? []).some((c) => c.holes?.across !== undefined || c.holes?.bar !== undefined),
  },
  {
    feature: "frame-ref",
    after: "0.0.65",
    what: "kernel-resolved frames and placements (post-boolean .face(), .faces(...).frame(), .in(), .mate(), symbolic .anchor())",
    uses: (n) =>
      n.op === "place" ||
      n.op === "define_anchor" ||
      selectorHasSymbolicFrame(n.selector) ||
      selectorHasSymbolicFrame(n.vertices) ||
      selectorHasSymbolicFrame((n.open as GraphNode | undefined)?.selector),
    doc: (doc) =>
      (doc.checks ?? []).some(
        (c) =>
          (c.turns as GraphNode | undefined)?.frame !== undefined ||
          (c.slides as GraphNode | undefined)?.frame !== undefined,
      ),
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
  const brief = runState.declaredBrief;
  runState.declaredBrief = undefined;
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
  if (runState.tracingHoles) throw new HolesTraced();
  if (runState.askedVariant !== undefined && !runState.declaredVariants) throw new Error(noVariants("this part", runState.askedVariant));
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

  const visit: VisitShape = (s: Shape): number => {
    const seen = ids.get(s);
    if (seen !== undefined) return seen;

    // Children first, so their ids exist by the time this node is emitted.
    const kids = s.children.map(visit);
    const node = s.toNode(kids, visit);
    if (s.tagName) node.tag = s.tagName;
    if (s.materialSpec) node.material = s.materialSpec;

    let id = nodes.length;
    nodes.push(node);
    ids.set(s, id);
    if (s.roundIndex !== undefined && runState.roundPrimitives[s.roundIndex]) runState.roundPrimitives[s.roundIndex].node = id;
    if (s.treatmentCall) treatments?.push({ node: id, ...s.treatmentCall });
    if (stacks) stacks[id] = s.createdAt;
    for (const { name, frame } of s.__s.definedKernelAnchors) {
      const frameJson = serializeFrameRef(frameToAst(frame), visit);
      const anchorId = nodes.length;
      nodes.push({ op: "define_anchor", child: id, name, frame: frameJson });
      if (stacks) stacks[anchorId] = s.createdAt;
      id = anchorId;
      ids.set(s, id);
    }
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
  const checks = checksOf(root, visit);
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
function checksOf(root: Record<string, unknown>, visit: VisitShape): Check[] | undefined {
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
  const read = checks.map((check, index) => motionsThroughFrames(check, `check ${index + 1}`, visit));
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
function motionsThroughFrames(holder: unknown, where: string, visit?: VisitShape): unknown {
  if (!isObject(holder) || holder instanceof Shape) return holder;
  const read: Record<string, unknown> = { ...holder };
  const turns = holder.turns;
  if (isObject(turns) && turns.about instanceof Frame) {
    if (turns.at !== undefined) {
      throw new Error(`${where}: turns.about is a frame, which is its own axis and point, its z through its origin; leave at out, or give about as a direction.`);
    }
    const sym = symbolicRefOf(turns.about);
    if (sym) {
      if (!visit) {
        throw new Error(`${where}: mechanism joints need a concrete numeric frame (mechanism laws are sampled before the kernel runs); pass a frame from frame(), a primitive's face(), or a numeric anchor.`);
      }
      const { about: _a, at: _p, ...rest } = turns;
      read.turns = { ...rest, frame: serializeFrameRef(sym, visit) };
    } else {
      read.turns = { ...turns, about: directionWord(turns.about.z), at: [...turns.about.origin] };
    }
  }
  const slides = holder.slides;
  if (isObject(slides) && slides.along instanceof Frame) {
    const sym = symbolicRefOf(slides.along);
    if (sym) {
      if (!visit) {
        throw new Error(`${where}: mechanism joints need a concrete numeric frame (mechanism laws are sampled before the kernel runs); pass a frame from frame(), a primitive's face(), or a numeric anchor.`);
      }
      const { along: _a, ...rest } = slides;
      read.slides = { ...rest, frame: serializeFrameRef(sym, visit) };
    } else {
      read.slides = { ...slides, along: directionWord(slides.along.z) };
    }
  }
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

export { describe, motionsThroughFrames, printTrickTags, returnedBodies };
