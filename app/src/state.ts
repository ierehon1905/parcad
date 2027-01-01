/**
 * Everything the window shares, as signals.
 *
 * The choice worth explaining is signals rather than component state, because
 * the obvious React shape would be wrong here. This app has one document and
 * one evaluation of it, and about eight places that need to read them: the
 * report, the titlebar's saved mark, the inspector, the section's travel, the
 * editor's own decorations, the exporter. Threading that through props would
 * put the whole application state in a root component and re-render the
 * viewport pane every time a hover changed a caption.
 *
 * More to the point, the evaluation cycle is not a render. It is a small state
 * machine — running, dirty, coalesce, re-enter — that predates this file and
 * has a debounce, an in-flight guard and an echo-breaking viewer id in it.
 * Signals let that machine stay exactly what it was and simply be *observed*,
 * which is the whole reason the port to Preact could be mechanical instead of a
 * rewrite of the part that is easiest to break quietly.
 *
 * The rule that keeps it honest: **nothing here computes a measurement.** Every
 * number a person reads comes out of `snapshot`, which is the object
 * `service.rs` built and every transport serialises. A signal in this file may
 * hold it, select it or say it is stale. It may not derive one.
 */

import { batch, computed, signal } from "@preact/signals";
import type { EditorView } from "codemirror";
import type * as dsl from "./dsl";
import type { AgentLink, KernelLoad, McpStatus } from "./backend";
import type { VertexPoint } from "./entities";
import type { Projects } from "./projects";
import type { PrintLayout } from "./print-view";
import { store, stored } from "./store";
import { holdPage } from "./hold-touches";
import { steadyHeight } from "./visible-height";
import type { FaceMaterial, Viewport } from "./viewport";

/**
 * One evaluation, as the host measured it.
 *
 * The same object, field for field, that an agent gets back from MCP's
 * `evaluate_part`: `service.rs` builds exactly one of these per evaluation and
 * every transport serialises it. Nothing in the frontend may compute a
 * measurement of its own — this window and a model looking at the same part
 * have to be reading the same numbers, and the only way to guarantee that is to
 * have one producer.
 *
 * Millimetres throughout. Triples are `[x, y, z]`.
 */
/** One place the print check has something to say about. */
export interface PrintFinding {
  kind: "pieces" | "floating" | "bed" | "on_edge" | "thin" | "collision" | "overhang";
  what: string;
  fix: string;
  body?: string;
  thickness_mm?: number;
  thin_kind?: "feather" | "wall" | "edge" | "corner" | "colour" | "thread";
  removed_mm3?: number;
  unsupported_mm2?: number;
  at?: [number, number, number];
  between?: [string, string];
  /** For `overhang`: the faces it is about by the kernel's own numbers, the one `what` opens with first. */
  faces?: number[];
  /** For `pieces`: each piece, largest first, and how far it starts above its body's bed. */
  pieces?: { size: [number, number, number]; bounds_min: [number, number, number]; bounds_max: [number, number, number]; volume_mm3: number; above_bed_mm: number }[];
}

/** One motion check as the reply carries it: the motion resolved, and the pose it came nearest at. */
export interface MotionReport {
  check: string;
  verdict: "passed" | "failed" | "uncertified";
  body: string;
  turn?: { axis: [number, number, number]; at: [number, number, number]; degrees: [number, number] };
  slide?: { direction: [number, number, number]; mm: [number, number] };
  least_clearance_mm?: number;
  against?: string;
  at_degrees?: number;
  at_mm?: number;
  closest_mm?: [[number, number, number], [number, number, number]];
  certified_above_mm?: number;
  deepest_mm?: number;
  deepest_at_mm?: [number, number, number];
  touches_from_degrees?: number;
  touches_from_mm?: number;
  /** Row-major 4×4 taking the body as drawn to the pose reported. */
  worst_pose?: number[];
  uncertified?: string;
  measurements: number;
}

/** One `moves` or `pushes` check over the mechanism: the pair and the drive value where it is worst. */
export interface MechanismReport {
  check: string;
  verdict: "passed" | "failed" | "uncertified";
  kind: "moves" | "pushes";
  /** The named movement it was measured over; absent for a mechanism of one drive. */
  movement?: string;
  a?: string;
  b?: string;
  least_clearance_mm?: number;
  widest_gap_mm?: number;
  deepest_mm?: number;
  at_drive?: number;
  /** Every moving body's row-major 4×4 at that drive value. */
  poses?: Record<string, number[]>;
  certified_above_mm?: number;
  uncertified?: string;
  measurements: number;
}

/** Bodies that move together on one drive, every joint resolved. */
export interface MechanismPath {
  /** What the script calls it, when the part names several. */
  name?: string;
  drive: [number, number];
  joints: {
    body: string;
    parent?: string;
    kind: "turn" | "slide" | "rides";
    /** A unit axis or direction; absent for a body that rides. */
    axis?: [number, number, number];
    at?: [number, number, number];
    /** `[drive, value]`, degrees or mm, straight between. */
    knots?: [number, number][];
  }[];
}

export interface EvaluationSnapshot {
  /** How the part stands on the printer's bed; absent for one with nothing to print. */
  print_layout?: PrintLayout;
  /** The part's own checks, judged on this build; absent when the script carries none. */
  checks?: {
    verdict: "passed" | "failed";
    passed: number;
    failed?: { check: string; mismatch?: string; measured_mm?: number; measured_mm3?: number; between?: [string, string]; also_failing?: string; why?: string }[];
    /** Every `turns` and `slides` check, swept: what a viewer needs to show the motion. */
    motions?: MotionReport[];
    /** Every `moves` and `pushes` check, swept over the whole mechanism: where it is worst. */
    mechanism?: MechanismReport[];
  };
  /** What the part is for, judged on every build; the verdict is `meets`, `unjudged`,
   *  `over: ...`, or the one line that says there is no brief to judge it by. */
  brief?: {
    verdict: string;
    envelope?: { given: [number, number, number]; measured: [number, number, number]; fits: boolean; over_mm?: number; on?: string };
    budget_cm3?: { given: number; measured: number; fits: boolean; over_cm3?: number };
    printer?: { given: string; fits?: boolean; note?: string };
    holds?: string[];
    gesture?: string;
    material?: string;
  };
  /** Pairs of alike holes that stand unmirrored: flagged until the script's
   *  brief says they are meant (`stated`). */
  symmetry?: {
    verdict: string;
    stated?: string;
    unmirrored: { what: string; body?: string; holes: boolean; alike: number; diameters_mm: number[]; at: [number, number, number][]; faces?: number[] }[];
  };
  /** Whether halves cut along a seam lock, pins line up a cut and pieces go into their pockets, measured by the kernel. */
  joints?: { verdict: string; joints: { by: "seam" | "pins" | "pocket"; bodies: [string, string]; locks: boolean; goes_together: boolean; what: string; fix?: string }[] };
  /** Whether the part prints, judged on every build: `failed` where nothing
   *  prints (under `floor_mm`), `flagged` for what may not print as drawn. */
  print_check?: {
    verdict: "passed" | "flagged" | "failed";
    failed?: PrintFinding[];
    flagged?: PrintFinding[];
    thinnest?: PrintFinding;
    /** Each body as it prints: its bed contact and overhang in that orientation. */
    bodies?: {
      body: string;
      up: string;
      declared: boolean;
      bed_mm2: number;
      footprint_fraction: number;
      unsupported_mm2: number;
      overhanging_faces: number;
      /** The faces with the most of it, largest first. */
      overhangs?: { tag?: string; surface: string; angle_deg: number; area_mm2: number; at: [number, number, number]; height_mm: number }[];
      /** Ceilings a line crosses wall to wall; `hanging_mm2` is what no straight strand carries. */
      bridges?: { tag?: string; span_mm: number; at: [number, number, number]; hanging_mm2?: number }[];
      support_mm3?: number;
      sampled: boolean;
    }[];
    floor_mm: number;
    minimum_mm: number;
    /** From the bed: 0 a flat ceiling, 90 a vertical wall. */
    overhang_deg: number;
    /** The default, or the brief's `overhangFromBedDeg`. */
    overhang_deg_from: string;
  };
  units: string;
  /** `solid`, `surface` (faces with no inside) or `mixed` (named bodies of both). */
  kind: "solid" | "surface" | "mixed";
  size: [number, number, number];
  bounds_min: [number, number, number];
  bounds_max: [number, number, number];
  /** The enclosed volume; absent for a surface, which encloses none. */
  volume_mm3?: number;
  area_mm2: number;
  centroid: [number, number, number];
  /** What is true of a surface: whether it is open, and where. */
  surface?: {
    area_mm2: number;
    open: boolean;
    faces: number;
    shells: number;
    free_edges: number;
    free_edge_length_mm: number;
    boundary_loops: number;
    open_chains?: number;
  };
  /** The thinnest and thickest any `.thicken(t)` measured. */
  thickened_mm?: { min: number; max: number };
  /** The kernel's own counts. */
  faces?: number;
  topological_edges?: number;
  triangles: number;
  resolution_mm: number;
  /** Whether the solid bodies' mesh closes; absent for a surface. */
  watertight?: boolean;
  non_manifold_edges?: number;
  /** Free-standing pieces of surface; one for a part, and for a part that
   *  returns several named bodies, their number when each is intact. */
  bodies: number;
  /** Closed surfaces inside another: a shell's cavity. */
  voids: number;
  /** The part's mechanism, resolved: what a viewer plays, checked or not. */
  mechanism?: MechanismPath;
  /** The same for a part that names its movements, one each; then `mechanism` is absent. */
  movements?: MechanismPath[];
  /** Each named body of a part that returns several, measured alone.
   *  Absent for a one-solid part. */
  named_bodies?: {
    name: string;
    kind: "solid" | "surface";
    /** A `.reference()` body: drawn and measured against the part, not part of it. */
    reference?: boolean;
    /** The groups the script returned it in, outermost first; what a `printedTogether` prints as is one. */
    group?: string[];
    volume_mm3?: number;
    faces: number;
    watertight?: boolean;
    /** Free-standing pieces inside this body: one when it is intact. */
    pieces: number;
  }[];
  /** How each pair of named bodies sits, on the exact solids. */
  between_bodies?: {
    a: string;
    b: string;
    verdict: "clear" | "touching" | "interfering" | "crossing";
    interference_mm3: number;
    clearance_mm?: number;
    /** How far one reaches into the other, when they interfere. */
    depth_mm?: number;
    deepest_mm?: [number, number, number];
    /** The surface they share, when they touch: a seat, or a corner at 0. */
    contact_mm2?: number;
    contact_patches?: number;
    contact_center_mm?: [number, number, number];
    /** How far apart they are beside that contact: a lid's lip to its wall. */
    gap_mm?: number;
    gap_at_mm?: [[number, number, number], [number, number, number]];
    /** The widest gap round one in a hole of the other, where a check names them. */
    loosest_mm?: number;
    /** In place of `clearance_mm` for a pair beyond the nearest, which alone
     *  are measured exactly: certainly clear, by at least this much. */
    clearance_at_least_mm?: number;
  }[];
  /** The surface in the part's lowest plane and how many patches it is in;
   *  what a printed part rests on. Absent only for an empty mesh. */
  stands_on?: {
    z_mm: number;
    area_mm2: number;
    patches: number;
    footprint_fraction: number;
    tolerance_mm: number;
  };
  tags: string[];
  /** Every cut that took material from a named feature besides its target:
   *  "grille cuts boss", with the mm³ it took and where. Absent when none did. */
  collisions?: {
    cut: string;
    target: string;
    feature: string;
    removed_mm3: number;
    at: [number, number, number];
    extent_mm: [number, number, number];
    body?: string;
  }[];
  treatments: {
    node: number;
    op: string;
    amount_mm: number;
    continuity?: string;
    /** Present when the selector caught inside and outside corners together. */
    mixed_corners?: string;
  }[];
  /** Shapes the root never reaches. Absent when there are none. */
  unused_nodes?: number;
  /** What the script reported with `note()`: requested, never measured. */
  notes?: {
    source: "from the script, not measured";
    values: { label: string; value: number | string | number[] }[];
    dropped?: number;
  };
  /** Which kernel measured this: `brep`, the only one. */
  backend: "brep";
  kernel_ms: number;
}

export interface Vec3 {
  x: number;
  y: number;
  z: number;
}

export type Bounds = { min: Vec3; max: Vec3 };

/** A visible B-rep edge. `id` is valid only for this evaluated result. */
export interface EdgeCurve {
  id: string;
  points: number[][];
  center: [number, number, number];
  direction: [number, number, number] | null;
  length_mm: number;
  /** Ephemeral source node when this final edge was generated by a treatment. */
  treatment_node?: number;
  /** Its two faces meet without a crease, as a fillet meets the faces it was rolled on. */
  tangent?: boolean;
}

/**
 * One face's triangles, as a span of the shared index buffer.
 *
 * `start` and `count` are in triangles, not indices. `face` is the face's
 * position in the kernel's own face traversal — the order `snapshot.faces`
 * counts — and deliberately not this run's position in the list: a face
 * carrying no triangulation contributes no run, so the two disagree exactly
 * where using the wrong one would still add up to a plausible total.
 */
export interface FaceRun {
  face: number;
  start: number;
  count: number;
}

/**
 * What one face is, measured off the B-rep rather than off its triangles.
 *
 * Position in `Evaluated.faces` is the face's own number — the same one
 * `FaceRun.face` carries — so the face under the pointer and the face described
 * here are the same face.
 */
export interface FaceSummary {
  area_mm2: number;
  centroid: [number, number, number];
  /** Faces sharing an edge with this one, by the same numbering. */
  adjacent: number[];
  surface: {
    /** `plane`, `cylinder`, `cone`, `sphere`, `torus`, `nurbs`, `other`. */
    kind: string;
    /** A plane's outward normal, or the axis of anything turned about one. */
    direction?: [number, number, number];
    radius?: number;
  };
  /**
   * Which graph nodes made this face, one chain per maker: the node that made
   * it first, then every op applied to it since, up to its body's root. Ids
   * index the graph's `nodes`. Of one evaluation only, like
   * `EdgeCurve.treatment_node`.
   */
  made_by?: number[][];
  /** The innermost `.material()` on this face, if any. */
  material?: FaceMaterial;
  /** The named body the face is on, for a part that returns several. */
  body?: string;
  /** Live feature tags carried by this face (nearest first), used by `on`. */
  tags?: string[];
}

export interface Evaluated {
  /** Arrays from the page's kernel, which sends the mesh as binary; numbers over HTTP and IPC. */
  positions: ArrayLike<number>;
  normals: ArrayLike<number>;
  indices: ArrayLike<number>;
  /** Logical edge curves. */
  edges: EdgeCurve[];
  /**
   * Where each face's triangles sit in `indices`, and which face each run is.
   * Optional on the wire; the viewport treats its absence as "faces are not
   * pickable here" rather than guessing at one.
   */
  face_runs?: FaceRun[];
  /** What each face is. Indexed by the kernel's own face number. */
  faces?: FaceSummary[];
  snapshot: EvaluationSnapshot;
  /** What `snapshot` does not say yet; absent when it is whole. */
  measuring?: Pending[];
  /**
   * Measured before this page was deployed rather than here, and standing in
   * only until the same graph has been built in front of the reader. Set by
   * the transport that shipped it; see `page/prebuilt.ts`.
   */
  shipped?: boolean;
}

/** A part of the snapshot still being measured, named by the field it fills. */
export interface Pending {
  /** `volume_mm3` also stands for the area, the centroid, the tag extents and the brief. */
  field: "volume_mm3" | "between_bodies" | "checks" | "print_check";
  /** Body pairs measured so far, of `of`; for `checks`, the motion pairs swept. */
  done?: number;
  of?: number;
}

/** One more step of what an evaluation left, and the snapshot as far as it goes. */
export interface Measuring {
  snapshot: EvaluationSnapshot;
  measuring?: Pending[];
  /** What the step took. */
  ms: number;
}

export interface TargetPreview {
  node: number;
  edges: EdgeCurve[];
  vertices: { id: string; point: [number, number, number]; degree: number }[];
  /** Tags whose live edge set is exactly this target, from the kernel. */
  provenance?: string[];
}

// ------------------------------------------------------------------ the part

/**
 * Which project is open, and whether the editor still matches what is on disk.
 *
 * The project folder is shared with the user's filesystem and with agents over
 * MCP, so "the file I opened" and "the text in front of me" genuinely can
 * disagree without anybody typing. The titlebar says which.
 */
export const openPath = signal<string | undefined>(undefined);
/** The source as last read from or written to disk, to tell dirty from clean. */
export const savedSource = signal("");
/** What is in the editor right now, updated on the keystroke. */
export const docSource = signal("");
/** The parts on disk, as of the last read. */
export const projects = signal<Projects | undefined>(undefined);

/** The open project's files: `part.js` first, then the modules beside it by path. */
export const fileNames = signal<string[]>(["part.js"]);
/** The file the editor shows. */
export const activeFile = signal("part.js");
/** Each module's text as last read from or written to disk; part.js's is `savedSource`. */
export const savedFiles = signal<Record<string, string>>({});
/** Each module's text as the window holds it now, updated on the keystroke. */
export const fileTexts = signal<Record<string, string>>({});
/** Files of the project taken out of it since it was last saved. */
export const removedFiles = signal<string[]>([]);
/** The file the last failed build points at, other than part.js, for its tab's mark. */
export const failedFile = signal<string | undefined>(undefined);

/** Whether a module differs from what is saved: new, edited, or renamed onto a new path. */
export function fileDirty(file: string): boolean {
  return fileTexts.value[file] !== savedFiles.value[file];
}

export const isDirty = computed(
  () =>
    openPath.value !== undefined &&
    (docSource.value !== savedSource.value ||
      removedFiles.value.length > 0 ||
      fileNames.value.some((file) => file !== "part.js" && fileDirty(file))),
);

// ------------------------------------------------------------ the evaluation

/**
 * Which part the geometry currently on screen belongs to.
 *
 * A failed build deliberately leaves the last good part rendered, so a broken
 * keystroke does not blank the viewport. That is only defensible while the
 * geometry is still *this* part's: if the first build after opening another one
 * fails, everything on screen — the solid, its volume, its watertightness —
 * describes a part the titlebar is no longer naming.
 */
export const drawnPath = signal<string | undefined>(undefined);
/** The last measurements, kept so a save can describe the part it saved. */
export const snapshot = signal<EvaluationSnapshot | undefined>(undefined);
/** The longest any build of the part on screen took since it was opened: an edit's reuses most of the one before, and a server that let the part go has to make all of it. */
export const longestBuildMs = signal<number | undefined>(undefined);
/** The open part's own measurements: none while the part before it is still what is on screen. */
export const ownSnapshot = computed(() => (drawnPath.value === openPath.value ? snapshot.value : undefined));

/** A part's file was renamed, or put in the trash: if it is the open one, what is drawn is still it. */
export function partMoved(from: string, to: string | undefined) {
  batch(() => {
    if (drawnPath.peek() === from) drawnPath.value = to;
    if (openPath.peek() === from) openPath.value = to;
  });
}
/** The last graph that evaluated cleanly, kept for export. */
export const lastGraph = signal<dsl.Doc | null>(null);
/**
 * Which of the part's variants `lastGraph` is; undefined for a part made in
 * one. What the switch shows pressed is ahead of it while a variant builds and
 * after one fails, so whatever names the geometry on screen reads this.
 */
export const lastVariant = signal<{ name: string; opens: boolean } | undefined>(undefined);
export const lastSource = signal("");
export const lastTreatments = signal<dsl.TreatmentSource[]>([]);
/**
 * For each node of `lastGraph`, the lines of the part's files on its creation
 * stack, innermost first, each as `madeByKey`: part.js's lines are their own
 * numbers, and a module's carry its place in `lastFiles`.
 */
export const lastNodeLines = signal<number[][]>([]);
/** The files of the last build, part.js first, and the text each was built from. */
export const lastFiles = signal<{ order: string[]; texts: Record<string, string> }>({ order: ["part.js"], texts: {} });

/** Lines a file may hold before its keys would reach the next file's. */
const MADE_BY_SPAN = 1_000_000;

/** A line of a file of the last build as one number: part.js's line itself, a module's offset past it. */
export function madeByKey(file: string, line: number): number | undefined {
  const index = lastFiles.peek().order.indexOf(file);
  return index < 0 || line >= MADE_BY_SPAN ? undefined : index * MADE_BY_SPAN + line;
}

/** The file and line a `madeByKey` names. */
export function madeByLine(key: number): { file: string; line: number } {
  return { file: lastFiles.peek().order[Math.floor(key / MADE_BY_SPAN)] ?? "part.js", line: key % MADE_BY_SPAN };
}
export const visibleEdges = signal<EdgeCurve[]>([]);
export const visibleVertices = signal<VertexPoint[]>([]);
/** How many final curves this evaluation traced back to an authored call. */
export const linkedEdgeCount = signal(0);
export const linkedMethods = signal<string[]>([]);

/** The part's own extent, so a section plane can only travel where there is
 *  material. Undefined once there is no part on screen. */
export const bounds = signal<Bounds | undefined>(undefined);

// -------------------------------------------------------------- the chrome

export type Tone = "" | "busy" | "failed";
export const status = signal<{ text: string; tone: Tone }>({ text: "ready", tone: "" });
/** How many of the browser's parts the sign-in that loaded this page put in the account; said beside the part until another is opened. */
export const cameAlong = signal(0);
/** The open part is a copy of a shared one that this page came for; said beside it until another is opened. */
export const copyArrived = signal(false);
/** The open part was saved where only this browser has it, and there is an account it could be kept in instead. */
export const savedHereOnly = signal(false);
export const errorText = signal("");

/** Whether a model is on the third transport. Undefined until first answered. */
export const mcp = signal<McpStatus | undefined>(undefined);

/** Whether this tab is open to agents, and by which link: ParCAD web only. */
export const agentLink = signal<AgentLink>({ kind: "off" });
/** Whether the panel that gives an agent that link is showing. */
export const agentPanel = signal(false);

/**
 * How far a kernel that has to be downloaded has got. Undefined whenever the
 * kernel is simply there, which is always under the two host transports.
 */
export const kernelLoad = signal<KernelLoad | undefined>(undefined);

// ------------------------------------------------------------- the selection

/**
 * The face under the pointer, when the exact kernel attributed one.
 *
 * `face` is the kernel's own face number, which is ephemeral in exactly the way
 * `edge@7` is — it is shown as a position within a count, never offered as
 * something to write into a script.
 */
export const hoveredFace = signal<{ face: number; triangles: number } | undefined>(undefined);

/** Face pinned by clicking in the viewport, so its selector can be copied. */
export const selectedFace = signal<{ face: number; triangles: number } | undefined>(undefined);

/** What the hovered face is, when the kernel described it. */
export const hoveredFaceSummary = computed(() =>
  hoveredFace.value ? lastFaces.value?.[hoveredFace.value.face] : undefined,
);

/**
 * The face descriptions of the part on screen.
 *
 * Kept beside the viewport's own copy rather than read back out of it: the
 * viewport owns triangles, and this is the measurement of what those triangles
 * are. See the island rule in app/CLAUDE.md.
 */
export const lastFaces = signal<FaceSummary[] | undefined>(undefined);

export const hoveredEdge = signal<EdgeCurve | undefined>(undefined);
export const selectedEdge = signal<EdgeCurve | undefined>(undefined);
export const hoveredVertex = signal<VertexPoint | undefined>(undefined);
export const selectedVertex = signal<VertexPoint | undefined>(undefined);

/** What the caret's treatment resolves to, once the kernel has answered. */
export const targetPreview = signal<
  { method: string; detail: string; resolved: boolean } | undefined
>(undefined);

// ------------------------------------------------------------- the view

// There is no kernel to choose and no mesh depth to set: the window evaluates
// with the exact kernel, whose mesh is a deflection bound and not a grid. A
// kernel toggle and a detail slider both lived here once and are gone rather
// than dimmed — see app/CLAUDE.md, "A control that cannot do anything is deleted".
/** The part as it is used, its pieces on the printer's bed, or a photo of it. */
export const view = signal<"model" | "print" | "photo">("model");
export const printView = computed(() => view.value === "print");
export const photoView = computed(() => view.value === "photo");

export const sectionAxis = signal<"" | "x" | "y" | "z">("");
export const sectionAt = signal(0);
export const sectionKeep = signal<"below" | "above">("below");

// -------------------------------------------------------------- the editor

/**
 * The live CodeMirror view.
 *
 * Not a signal: it is an identity rather than a value, nothing re-renders when
 * it changes, and it is set exactly once when the editor island mounts. A box
 * rather than a bare `let` so importers see the assignment.
 */
export const editorRef: { current: EditorView | undefined } = { current: undefined };

/** The editor, or a loud failure. Called only from paths that need one. */
export function editor(): EditorView {
  if (!editorRef.current) throw new Error("the editor is not mounted yet");
  return editorRef.current;
}

/**
 * The live three.js scene, for the same reason and on the same terms.
 *
 * Both islands own DOM that a virtual DOM must not touch: CodeMirror maintains
 * its own view of the document, and three.js owns a canvas. They are mounted by
 * components, which is where the element comes from, and reached from the
 * machinery below through these boxes.
 */
export const viewportRef: { current: Viewport | undefined } = { current: undefined };

/** Only a hidden editor is written down; showing the code is the default. */
const CODE_VISIBLE = "parcad.code.visible";
const PARTS_VISIBLE = "parcad.parts.visible";

/**
 * Whether the source is on screen at all.
 *
 * Remembered between sessions, because a window arranged to show only the part
 * — on a second screen, or while a model is doing the authoring — should still
 * be that window tomorrow. The editor itself is never unmounted when this is
 * false: CodeMirror owns the document, the undo history and the evaluation
 * cycle that starts with it, and none of that is a view.
 */
export const codeVisible = signal(stored(CODE_VISIBLE) !== "0");

codeVisible.subscribe((visible) => store(CODE_VISIBLE, visible ? null : "0"));

const NARROW = typeof matchMedia === "undefined" ? undefined : matchMedia("(max-width: 767px)");

/**
 * Whether the window is as narrow as a phone held upright. There the part
 * sits above the editor pane instead of beside it and the sidebar covers both,
 * which is `max-md:` on the elements; this is for what a class cannot say.
 */
export const narrow = signal(NARROW?.matches ?? false);

NARROW?.addEventListener("change", (now) => (narrow.value = now.matches));

/**
 * How much of the window's height can be seen, while a phone's keyboard
 * covers the foot of the page without resizing it, as iOS does. Undefined
 * wherever the whole window is visible.
 */
export const visibleHeight = signal<number | undefined>(undefined);

/**
 * Lay the window out in what the keyboard leaves visible, so the part stays
 * above the field being typed in. Left alone, iOS pans the page up instead:
 * the titlebar and the part leave the screen, and a page that does not scroll
 * can be left panned when the keyboard goes.
 */
export function watchVisibleHeight(): (() => void) | undefined {
  const view = typeof window === "undefined" ? undefined : window.visualViewport;
  if (!view) return undefined;
  let release: (() => void) | undefined;
  const { moved, stop } = steadyHeight(
    () => ({
      height: view.height,
      scale: view.scale,
      page: document.documentElement.clientHeight,
      panned: window.scrollY + view.offsetTop,
    }),
    (height) => {
      visibleHeight.value = height;
      if (height !== undefined) release ??= holdPage(() => view.scale > 1);
      else {
        release?.();
        release = undefined;
      }
    },
    () => window.scrollTo(0, 0),
  );
  view.addEventListener("resize", moved);
  view.addEventListener("scroll", moved);
  return () => {
    stop();
    release?.();
    view.removeEventListener("resize", moved);
    view.removeEventListener("scroll", moved);
  };
}

/**
 * Whether the sidebar is shown, remembered per browser. Shown by default
 * in a window wide enough to keep the editor and the view beside it. A narrow
 * window opens without it and remembers nothing: there it covers the part.
 */
export const browserOpen = signal(
  narrow.peek()
    ? false
    : stored(PARTS_VISIBLE) === null
      ? typeof window !== "undefined" && window.innerWidth >= 1200
      : stored(PARTS_VISIBLE) === "1",
);

browserOpen.subscribe((visible) => {
  if (!narrow.peek()) store(PARTS_VISIBLE, visible ? "1" : "0");
});

/** Bumped each time the parts are asked for, so the sidebar's search takes the keys again. */
export const browserAsked = signal(0);

/** What the sidebar shows: the open part's bodies and features, or every part there is. */
export const sidebarTab = signal<"part" | "parts">("part");

export type EditorTab = "code" | "problems" | "assistant";

/** What the editor pane shows: the source, what is wrong with the part it builds, or the host's assistant. */
export const editorTab = signal<EditorTab>("code");

const EDITOR_TAB = "parcad.editor.tab";
const ASSISTANT_MET = "parcad.assistant.met";
let tabChosen = false;

/** The tab a person pressed. Leaving the assistant for the code is remembered, so the next load opens on the code. */
export function chooseEditorTab(tab: EditorTab) {
  tabChosen = true;
  editorTab.value = tab;
  store(EDITOR_TAB, tab === "assistant" ? null : "code");
}

/**
 * The host has said it has an assistant: a window opens on it, unless the
 * person chose the code here before or has pressed a tab while the host was
 * answering. An address ending in `#assistant` opens on it whatever was chosen.
 */
export function openOnAssistant() {
  const asked = typeof location !== "undefined" && location.hash === "#assistant";
  if (asked || (!tabChosen && stored(EDITOR_TAB) !== "code")) editorTab.value = "assistant";
}

/** A phone's keyboard is up: what is left of the screen goes to the part and to what is being typed, and the titlebar waits. */
export const keyboardUp = computed(() => narrow.value && visibleHeight.value !== undefined);

/**
 * A phone's keyboard is up over the assistant. The editor pane is then only
 * the field and its button, and the part has what is left above them: the
 * conversation waits until the keyboard goes.
 */
export const askingOnPhone = computed(() => keyboardUp.value && editorTab.value === "assistant");

/** Whether this browser's person has built with the assistant or closed its invitation: either ends the invitation. */
export const assistantMet = signal(stored(ASSISTANT_MET) === "1");

assistantMet.subscribe((met) => store(ASSISTANT_MET, met ? "1" : null));

/** What the snapshot on screen does not say yet: measured after the part is drawn. */
export const measuring = signal<readonly Pending[]>([]);

/** Bodies the person hid from the view, by name, in the part on screen. */
export const hiddenBodies = signal<ReadonlySet<string>>(new Set());

/** The tree's unfolded groups, each by its part and its path in it, so a part come back to is as it was left. */
export const unfoldedGroups = signal<ReadonlySet<string>>(new Set());

/** Bodies drawn solid while every other one is faint: whatever the pointer is on in the tree or the problems. */
export const focusedBodies = signal<readonly string[]>([]);

export function setStatus(text: string, tone: Tone = "") {
  status.value = { text, tone };
}
