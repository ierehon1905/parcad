import { isObject } from "../selectors";
import { type Doc, type Requirement } from "./build";
import { frameRefHasAim, selectorHasSymbolicFrame } from "./frame-ref";
import { isPair, type P2 } from "./section";
import { runState } from "./state";

export type GraphNode = Record<string, unknown>;

function sectionEntriesOf(node: GraphNode): unknown[] {
  const lists: unknown[] = [node.profile, node.curve];
  if (Array.isArray(node.holes)) {
    for (const hole of node.holes) lists.push(hole);
  }
  if (Array.isArray(node.sections)) {
    for (const section of node.sections) lists.push((section as GraphNode)?.outline, (section as GraphNode)?.curve);
  }
  const entries: unknown[] = [];
  const walk = (list: unknown) => {
    if (!Array.isArray(list)) return;
    for (const entry of list) {
      entries.push(entry);
      if (entry && typeof entry === "object" && !Array.isArray(entry)) {
        walk((entry as GraphNode).inset);
        walk((entry as GraphNode).outset);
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
    feature: "printer-bed",
    after: "0.0.77",
    what: "a printer given by its own size (brief: { printer: { bed: [300, 300, 280] } })",
    uses: () => false,
    doc: (doc) => typeof doc.brief?.printer === "object",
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
    doc: (doc) => doc.mechanism !== undefined || doc.movements !== undefined || (doc.checks ?? []).some((c) => c.moves !== undefined || c.pushes !== undefined),
  },
  {
    feature: "named-movements",
    after: "0.0.77",
    what: "a mechanism of several named movements (mechanism: { \"left key\": {...}, ring: {...} })",
    uses: () => false,
    doc: (doc) => doc.movements !== undefined,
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
    what: "a brief carried in the part (brief: { envelope, budgetCm3, ... })",
    uses: () => false,
    doc: (doc) => doc.brief !== undefined,
  },
  {
    feature: "overhang-angle",
    after: "0.0.37",
    what: "the overhang angle a brief states (brief: { overhangFromBedDeg })",
    uses: () => false,
    doc: (doc) => doc.brief?.overhangFromBedDeg !== undefined,
  },
  {
    feature: "accepted-supports",
    after: "0.0.67",
    what: "the user's word that they print with supports (brief: { supports })",
    uses: () => false,
    doc: (doc) => doc.brief?.supports !== undefined,
  },
  {
    feature: "stated-asymmetry",
    after: "0.0.48",
    what: "the user's reason an unmirrored pair is meant (brief: { asymmetric })",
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
    after: "0.0.77",
    what: "a cut along a seam that locks (.splitAt(0, { up: \"x\", seam: \"puzzle\" }))",
    uses: (n) => n.op === "split_at" && n.seam !== undefined,
  },
  {
    feature: "loose-pins",
    after: "0.0.77",
    what: "a cut kept in line by loose pins (.splitAt(150, { pins: 2 }))",
    uses: (n) => n.op === "pin" || (n.op === "split_at" && n.pins !== undefined),
  },
  {
    feature: "cut-marks",
    after: "0.0.77",
    what: "the same number on both sides of a cut (.splitAt(150, { mark: true }))",
    uses: (n) => n.op === "mark",
  },
  {
    feature: "drop-in",
    after: "0.0.77",
    what: "pieces that drop into a body with room round them (dropIn({ body, coat }))",
    uses: (n) => n.op === "step_in",
  },
  {
    feature: "hole-sections",
    after: "0.0.107",
    what: "a check of a hole that is not round, or of the bar that goes in (holes: { across, bar })",
    uses: () => false,
    doc: (doc) => (doc.checks ?? []).some((c) => c.holes?.across !== undefined || c.holes?.bar !== undefined),
  },
  {
    feature: "widest-gap",
    after: "0.0.107",
    what: "a check of the widest gap round a body in a hole (clear: [a, b], atMost)",
    uses: () => false,
    doc: (doc) => (doc.checks ?? []).some((c) => c.atMost !== undefined),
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
    feature: "body-groups",
    after: "0.0.77",
    what: "bodies in groups (return { display: { ring, glass } })",
    uses: (n) => n.op === "bodies" && Array.isArray(n.bodies) && n.bodies.some((b) => (b as GraphNode)?.group !== undefined),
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
        (e) => !isPair(e) && !!e && typeof e === "object" && !("fit" in e) && !("inset" in e) && !("outset" in e),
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
      (n.op !== "select_body" && usesSelectorV2(n.selector, false)) ||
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
  {
    feature: "extrude-holes",
    after: "0.0.77",
    what: "2D extruded regions with holes (extrude({ outer, holes }, height))",
    uses: (n) => n.op === "extrude" && Array.isArray(n.holes) && n.holes.length > 0,
  },
  {
    feature: "composable-groups",
    after: "0.0.77",
    what: "composable multi-body groups (group({ ... }) transformed, placed, anchored, or mated as one unit)",
    uses: (n) => n.op === "group" || n.op === "group_member",
  },
  {
    feature: "frame-aim",
    after: "0.0.77",
    what: "kernel-resolved frame aiming (.toward(target, { up }) and .awayFrom(target, { up }))",
    uses: (n) => frameRefHasAim(n),
    doc: (doc) =>
      (doc.checks ?? []).some(
        (c) =>
          frameRefHasAim((c.turns as GraphNode | undefined)?.frame) ||
          frameRefHasAim((c.slides as GraphNode | undefined)?.frame),
      ),
  },
  {
    feature: "mate-options",
    after: "0.0.77",
    what: "mate standoff/twist/flush options (.mate(mine, target, { gap, turn, flush }))",
    uses: (n) => {
      if (n.op !== "place" || !isObject(n.anchor) || n.anchor.kind !== "mate_frame") return false;
      const a = n.anchor as Record<string, unknown>;
      return (typeof a.gap === "number" && a.gap !== 0) || (typeof a.turn === "number" && a.turn !== 0) || a.flush === true;
    },
  },
  {
    feature: "select-body",
    after: "0.0.77",
    what: "selector-based piece selection (.piece({ at, in, size, nearest }))",
    uses: (n) => n.op === "select_body",
  },
  { feature: "outset-sections", after: "0.0.108", what: "outset sections (outset(outline, d))", uses: (n) => entryHas(n, "outset") },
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

/** @internal The graph with the brief its run declared, and the version it needs. */
export function stamped(doc: Doc): Doc {
  // A brief belongs to the run that declared it, and `build` is the end of
  // that run: taking it here is what keeps one script's brief off the next.
  const brief = runState.declaredBrief;
  runState.declaredBrief = undefined;
  runState.briefCalled = false;
  const withBrief = brief ? { ...doc, brief } : doc;
  const requires = GRAPH_FEATURES.filter((f) => withBrief.nodes.some(f.uses) || f.doc?.(withBrief)).map(({ feature, after, what }) => ({
    feature,
    after,
    what,
  }));
  return requires.length ? { ...withBrief, requires } : withBrief;
}
