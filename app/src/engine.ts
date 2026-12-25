/**
 * Wiring: editor -> DSL -> intent graph -> Rust core -> viewport.
 *
 * The script runs here in the webview rather than in an embedded interpreter,
 * because the webview already has a very good JavaScript engine and the script
 * does no geometry — it only builds a graph. Everything expensive happens in
 * Rust.
 *
 * This file is the machinery, and it is deliberately not components. The
 * evaluation cycle is a small state machine with a debounce, an in-flight
 * guard and a coalescing flag; the live session has an echo rule that depends
 * on an identity minted once per window. None of that is a render, and the
 * Preact port left every line of it alone — the components in `ui/` observe the
 * signals in `state.ts` that these functions write.
 */

import { isolateHistory } from "@codemirror/commands";
import { Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import * as backend from "./backend";
import * as dsl from "./dsl";
import { Shape } from "./dsl";
import { setTreatmentHover } from "./editor-marks";
import { verticesFromEdges } from "./entities";
import { formatSource } from "./format";
import { readFile as readModule } from "./modules";
import * as projectFiles from "./project-files";
import { describeProjects, label as projectLabel, partAt, projectSourceOf } from "./projects";
import { instrumentTreatmentCalls, sourceOffset, treatmentAtCursor, treatmentCallRange } from "./source-link";
import { shortestUniqueSelector } from "./shortest-selector";
import * as S from "./state";
import { store, stored } from "./store";
import type { EdgeCurve, Evaluated, TargetPreview } from "./state";
import * as variants from "./variant-sweep";
import type { Shown } from "./backend";
import { bodySpans, type Geometry } from "./viewport";

/** Whether the camera has been framed on this part yet. */
let framed = false;
/**
 * Which part the geometry currently on screen belongs to.
 *
 * A failed build deliberately leaves the last good part rendered, so a broken
 * keystroke does not blank the viewport. That is only defensible while the
 * geometry is still *this* part's: if the first build after opening another one
 * fails, everything on screen — the solid, its volume, its watertightness —
 * describes a part the titlebar is no longer naming.
 */
let shownPath: string | undefined;
let targetPreviewRequest = 0;
/** A save is between reading the editor and writing the disk. */
let saving = false;
/** A clicked treatment keeps its authored chain visible after pointer-leave. */
let pinnedTreatment: dsl.TreatmentSource | undefined;

interface BuiltGraph {
  graph: dsl.Doc;
  source: string;
  /** The modules it was built with, by path. */
  files: Record<string, string>;
  treatments: dsl.TreatmentSource[];
  /** For each graph node, the script lines on its creation stack, innermost first. */
  nodeLines: number[][];
  /** What the script reported with `note()`; shown as requested, not measured. */
  notes?: S.EvaluationSnapshot["notes"];
  /** The variants the part declares, and which one this is. */
  variants?: dsl.DeclaredVariants;
  /** The line of the project that made each node. */
  madeAt: (dsl.FileFrame | undefined)[];
}

/** The snapshot's bounds in the shape the viewport and the section take. */
export function boundsOf(snapshot: S.EvaluationSnapshot): S.Bounds {
  const v = ([x, y, z]: [number, number, number]) => ({ x, y, z });
  return { min: v(snapshot.bounds_min), max: v(snapshot.bounds_max) };
}

// ------------------------------------------------------------ the eval cycle

let timer: number | undefined;
let running = false;
let dirty = false;

/**
 * Re-evaluate shortly after typing stops.
 *
 * Short enough to feel live, long enough that a burst of keystrokes is one
 * evaluation rather than twenty.
 *
 * 350 ms was chosen when a rebuild cost 300-450 ms, so the wait and the work
 * were the same size. The kernel now answers this window in 71-103 ms on the
 * bracket, which made the timer the longer half of the latency — you were
 * waiting on the clock rather than on the geometry. 120 ms roughly halves what
 * a keystroke feels like and still coalesces an ordinary typing burst.
 */
const DEBOUNCE_MS = 120;

/** When this window last typed or built, for background work to keep out of its way. */
let lastActive = 0;

/** The text was edited: build it shortly, and forget what was measured of any variant of it now. */
export function schedule() {
  edits++;
  variants.forget();
  switching = false;
  buildShortly();
}

function buildShortly() {
  lastActive = performance.now();
  window.clearTimeout(timer);
  timer = window.setTimeout(run, DEBOUNCE_MS);
}

/** How many edits this window has seen: a build that ends after another began has measured the text before it. */
let edits = 0;

/** The next build shows another variant of the same text, so what is measured of the others stands. */
let switching = false;

/** Put another of the part's variants on screen. */
export function showVariant(name: string) {
  const part = variants.declared.peek();
  if (!part || name === variants.shown.peek()) return;
  variants.stop();
  variants.chosen.value = name === part.default ? undefined : name;
  switching = true;
  window.clearTimeout(timer);
  void run();
}

/** How long the window has neither typed nor built; 0 while it is building. */
export function quietForMs(): number {
  return running ? 0 : performance.now() - lastActive;
}

export async function run() {
  if (running) {
    // Coalesce: remember that something changed and pick it up on the way out.
    dirty = true;
    return;
  }
  running = true;
  dirty = false;
  if (switching) switching = false;
  else variants.forget();

  // While a build that travelled with the page is what the viewport shows, the
  // status keeps saying so rather than plain "evaluating".
  S.setStatus(showingShipped ? "built before this page was served, rebuilding it here" : "evaluating", "busy");

  // Tell the host what this window is showing, on the same debounce. Without
  // this an agent's get_session would report the last thing it wrote itself
  // rather than what the user has typed since. Pushing even a script that will
  // fail to build below is the point — a broken draft is still what is on
  // screen. Awaited, because the revision it answers with is what the report
  // after the evaluation names.
  const source = projectFiles.partText();
  const files = projectFiles.moduleTexts();
  const name = S.openPath.value ?? null;
  const push = (base: number | null) => backend.pushSession(name, source, viewerId, base, files).catch(() => undefined);
  let pushed = await push(sessionRevision);
  if (pushed && openedHere !== undefined && openedHere === name) {
    // A part just opened here is what is on screen, whatever part the session moved to while this window was not listening.
    if ((pushed.name ?? null) !== name) pushed = await push(pushed.revision);
    openedHere = undefined;
  }
  let revision: number | undefined;
  if (pushed && pushed.script === source && (pushed.name ?? null) === name && projectFiles.sameFiles(pushed.files ?? {}, files)) {
    revision = pushed.revision;
    sessionRevision = Math.max(sessionRevision ?? 0, pushed.revision);
  }

  let drawn: { result: Evaluated; graph: dsl.Doc; notes: BuiltGraph["notes"] } | undefined;
  const asked = variants.chosen.peek();
  const textBuilt = edits;
  try {
    const built = await buildWithParts(source, files, asked).catch((e) => {
      // The edit took away the variant on screen: the part as it opens is what there is to show.
      if (asked === undefined || !(e instanceof Error) || !variants.isGone(e.message)) throw e;
      S.failedFile.value = undefined;
      if (variants.chosen.peek() === asked) variants.chosen.value = undefined;
      return buildWithParts(source, files);
    });
    nodeLines = built.madeAt;
    variants.declared.value = built.variants;
    const result = await backend.evaluate<Evaluated>(built.graph, { part: name ?? undefined, source });
    // The host measured the graph; the notes came out of the script here.
    if (built.notes) result.snapshot.notes = built.notes;

    S.lastGraph.value = built.graph;
    S.lastVariant.value = built.variants && { name: built.variants.built, opens: built.variants.built === built.variants.default };
    S.lastSource.value = built.source;
    S.lastTreatments.value = built.treatments;
    S.lastFiles.value = { order: ["part.js", ...Object.keys(built.files).sort()], texts: { ...built.files, "part.js": built.source } };
    S.lastNodeLines.value = built.nodeLines;
    // Resolved targets belong to one graph. A cached count that outlived the
    // edit that changed it would be a confident wrong answer.
    resolvedTargets.clear();
    const shown = show(result);
    // The picker's card is a picture of the part as it opens.
    if (name !== null && !result.shipped && S.lastVariant.peek()?.opens !== false) held = { ...shown, source: built.source, files, path: name };
    previewTreatmentAtCursor();
    clearError();
    S.failedFile.value = undefined;
    S.setStatus(reportOf(result), result.shipped || S.measuring.value.length ? "busy" : "");
    if (revision !== undefined) {
      report({ id: viewerId, revision, built: true, volume_mm3: result.snapshot.volume_mm3, variant: built.variants?.built });
    }
    drawn = { result, graph: built.graph, notes: built.notes };
  } catch (e) {
    e = e instanceof Error ? new Error(locateNodes(e.message)) : e;
    showError(e);
    const of = asked ?? variants.declared.peek()?.default;
    if (of !== undefined && textBuilt === edits) variants.keep(of, { error: e instanceof Error ? e.message : String(e) });
    const still = S.lastVariant.peek()?.name;
    S.setStatus(shownPath === undefined ? "failed" : `failed · showing ${still === undefined || still === of ? "the last part that built" : `${still}, the last that built`}`, "failed");
    if (revision !== undefined) {
      report({ id: viewerId, revision, built: false, error: e instanceof Error ? e.message : String(e) });
    }
  }
  try {
    if (drawn) await measureRest(drawn.result, drawn.graph, drawn.notes);
  } finally {
    running = false;
    lastActive = performance.now();
    if (dirty) {
      buildShortly();
    }
  }
  const whole = S.snapshot.peek();
  const of = S.lastVariant.peek()?.name;
  if (dirty || textBuilt !== edits || !drawn || of === undefined || !whole || S.measuring.peek().length) return;
  variants.keep(of, { snapshot: whole });
  void variants.measureTheRest(async (variant) => {
    const built = await buildWithParts(source, files, variant);
    return { graph: built.graph, same: built.variants?.same_in_every };
  }, quietEnough, backend);
}

/** Quiet this long before a step of another variant: in a page every step is the one kernel's, which an edit waits for. */
const QUIET_MS = { page: 1500, host: 300 };

async function quietEnough(): Promise<void> {
  const enough = backend.kernelInPage ? QUIET_MS.page : QUIET_MS.host;
  for (let quiet = quietForMs(); quiet < enough; quiet = quietForMs()) {
    await new Promise((resolve) => setTimeout(resolve, enough - quiet));
  }
}

/**
 * Fill in what the evaluation on screen left in `measuring`, a step at a
 * time, until the snapshot is whole or the editor has moved on.
 *
 * Still inside `run`, so an edit meanwhile waits for the step in flight —
 * at most a second of body pairs, or one sweep — and the worker that holds
 * this build is the one that measures it. A step that lands after an edit,
 * or after another part was drawn, is dropped: its numbers describe geometry
 * no longer on screen.
 */
async function measureRest(result: Evaluated, graph: dsl.Doc, notes: BuiltGraph["notes"]) {
  const drawing = drawings;
  let ms = 0;
  while (S.measuring.value.length && !dirty && drawing === drawings) {
    let step: S.Measuring;
    try {
      step = await backend.measure<S.Measuring>(graph);
    } catch (e) {
      if (dirty || drawing !== drawings) return;
      // Measuring the bodies is where a mesh that is not the solid is refused, and it is on screen.
      const refused = S.measuring.value[0]?.field === "volume_mm3";
      if (refused) discardShownPart();
      showError(e instanceof Error ? new Error(locateNodes(e.message)) : e);
      S.setStatus(refused ? "failed" : `built in ${result.snapshot.kernel_ms} ms · could not measure the rest`, "failed");
      return;
    }
    if (dirty || drawing !== drawings) return;
    ms += step.ms;
    if (notes) step.snapshot.notes = notes;
    S.snapshot.value = step.snapshot;
    S.measuring.value = step.measuring ?? [];
    S.setStatus(reportOf(result, ms), S.measuring.value.length ? "busy" : "");
  }
}

/** An evaluation's mesh in the shape the viewport draws. */
export function geometryOf(result: Evaluated): Geometry {
  const faces = result.faces;
  return {
    positions: result.positions instanceof Float32Array ? result.positions : new Float32Array(result.positions),
    normals: result.normals instanceof Float32Array ? result.normals : new Float32Array(result.normals),
    indices: result.indices instanceof Uint32Array ? result.indices : new Uint32Array(result.indices),
    edges: result.edges,
    faceRuns: result.face_runs,
    faceMaterials: faces?.map((face) => face.material),
    bodies:
      result.snapshot.named_bodies && result.face_runs && faces
        ? bodySpans(result.face_runs, (face) => faces[face]?.body)
        : undefined,
  };
}

/** A saved part the script imported, as reading it last answered: its part.js and the files beside it. */
type PartSource = { source: string; files: Record<string, string> } | { error: string };

/** Each file's rewrite (`modules.ts`), by its path and text, so only the file just typed in is read again. */
const bodies = new Map<string, string>();
function moduleBody(file: string, source: string, isModule: boolean): string {
  const key = `${isModule}\0${file}\0${source}`;
  let body = bodies.get(key);
  if (body === undefined) {
    if (bodies.size > 256) bodies.clear();
    body = readModule(file, source, isModule).body;
    bodies.set(key, body);
  }
  return body;
}

/** Thrown by the reader for a part not fetched yet: not an `Error`, so no layer of the DSL wraps it. */
class PartNotLoaded {
  constructor(readonly name: string) {}
}

/** The parts the last build imported, read again before the next so an edit to one shows. */
let importedParts: string[] = [];

/** A font a build asked for: the file, the imported part whose folder it is in (none for the open part's), and every character asked. */
type FontAsked = { file: string; part: string | undefined; characters: string };
/** A font as the host last answered for the characters asked. */
type FontSource = FontAsked & ({ table: dsl.FontTable } | { error: string });

/** Thrown by the font reader for characters not fetched yet, as {@link PartNotLoaded} is for a part. */
class FontNotLoaded {
  constructor(readonly asked: FontAsked) {}
}

/** The fonts the last build read, read again before the next so a replaced file shows. */
let readFonts: FontAsked[] = [];

const fontKey = (file: string, part: string | undefined) => `${part ?? ""}\n${file}`;

/**
 * {@link buildGraph}, with every part it imports and every font it lays out
 * read from the host first. A part's script runs synchronously and the host
 * answers asynchronously, so a part first imported by this build — or a font
 * asked for characters not fetched yet — stops it, is fetched, and the build
 * runs again from the top.
 */
async function buildWithParts(source: string, files: Record<string, string> = {}, variant?: string): Promise<BuiltGraph> {
  const read = (name: string): Promise<[string, PartSource]> =>
    backend.readProjectFiles(name).then(
      (project) => [name, { source: project.script, files: project.files }],
      (e) => [name, { error: e instanceof Error ? e.message : String(e) }],
    );
  const readFont = (asked: FontAsked): Promise<[string, FontSource]> => {
    const key = fontKey(asked.file, asked.part);
    const owner = asked.part ?? S.openPath.value;
    if (!owner) {
      const error = `text's font ${JSON.stringify(asked.file)} is read from the part's own folder, and this part is not saved yet: save it, then put the font in its folder`;
      return Promise.resolve([key, { ...asked, error }]);
    }
    return backend.readFont(owner, asked.file, asked.characters).then(
      (table) => [key, { ...asked, table }],
      (e) => [key, { ...asked, error: e instanceof Error ? e.message : String(e) }],
    );
  };
  const [parts, fonts] = await Promise.all([
    Promise.all(importedParts.map(read)).then((read) => new Map(read)),
    Promise.all(readFonts.map(readFont)).then((read) => new Map(read)),
  ]);
  for (;;) {
    const used = new Set<string>();
    const usedFonts = new Map<string, FontAsked>();
    dsl.__parcadReadPartsWith((name) => {
      const part = parts.get(name);
      if (!part) throw new PartNotLoaded(name);
      used.add(name);
      if ("error" in part) throw new Error(`importPart(${JSON.stringify(name)}): ${part.error}`);
      return part.source;
    }, { ...dsl });
    dsl.__parcadReadFilesWith({
      read: (part, file) => {
        const held = part === undefined ? files : (() => {
          const imported = parts.get(part);
          return imported && "files" in imported ? imported.files : {};
        })();
        if (file in held) return held[file];
        const others = Object.keys(held);
        throw new Error(`there is no ${file} in ${part ?? "this part"}${others.length ? `; its files are ${others.join(", ")}` : ""}`);
      },
      body: (_part, file, text, isModule) => moduleBody(file, text, isModule),
    });
    dsl.__parcadReadFontsWith((file, characters, part) => {
      const key = fontKey(file, part);
      const font = fonts.get(key);
      if (!font || [...characters].some((ch) => !font.characters.includes(ch))) {
        throw new FontNotLoaded({ file, part, characters: [...new Set((font?.characters ?? "") + characters)].join("") });
      }
      usedFonts.set(key, { file, part, characters: font.characters });
      if ("error" in font) throw new Error(font.error);
      return font.table;
    });
    try {
      const built = buildGraph(source, files, variant);
      importedParts = [...used];
      readFonts = [...usedFonts.values()];
      return built;
    } catch (e) {
      if (e instanceof FontNotLoaded) {
        const [key, font] = await readFont(e.asked);
        fonts.set(key, font);
        continue;
      }
      if (!(e instanceof PartNotLoaded)) throw e;
      const [name, part] = await read(e.name);
      parts.set(name, part);
    }
  }
}

/**
 * Run a script and flatten what it returns.
 *
 * The DSL is injected as named parameters rather than as globals, so a script
 * cannot accidentally depend on anything the page happens to have lying around.
 */
function buildGraph(source: string, files: Record<string, string> = {}, variant?: string): BuiltGraph {
  const api = { ...dsl } as Record<string, unknown>;
  const names = Object.keys(api);

  let fn: (...args: unknown[]) => unknown;
  try {
    const executable = instrumentTreatmentCalls(projectFiles.partState(), source);
    fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", executable)), undefined, "part.js");
  } catch (e) {
    throw atLine("the script did not parse", e, source);
  }
  const [label] = dsl.__parcadLabelledPartKeys(source);
  if (label) throw new Error(label.message);

  const { graph, treatments, stacks } = dsl.__parcadRunPart(() => {
    dsl.__parcadTakeNotes();
    let result: unknown;
    try {
      result = fn(...names.map((n) => api[n]));
    } catch (e) {
      if (e instanceof PartNotLoaded || e instanceof FontNotLoaded || dsl.__parcadRunsAgain(e)) throw e;
      // A part's own `const clearance` hides parcad's above it too, which the engine's words never say.
      const shadowed = e instanceof ReferenceError ? dsl.__parcadShadowedBuiltins(source, names) : [];
      if (shadowed.length) {
        const named = new Error(dsl.__parcadShadowedBuiltinMessage(shadowed, (e as Error).message));
        named.stack = (e as Error).stack;
        throw atLine("the script threw", named, source);
      }
      throw atLine("the script threw", e, source);
    }
    if (!(result instanceof Shape) && (typeof result !== "object" || result === null)) {
      throw new Error(
        "the script must return a shape, or an object of named shapes for a part in several bodies.\n" +
          "End it with something like:  return body.cut(hole)   or   return { base, lid }",
      );
    }
    const treatments: dsl.TreatmentSource[] = [];
    const stacks: (string | undefined)[] = [];
    return { graph: dsl.build(result as dsl.Part, treatments, stacks), treatments, stacks };
  }, undefined, variant);
  const declared = dsl.__parcadTakeVariants();
  // The made-by marks read every file's lines, as keys of this build's files;
  // a kernel refusal names a line of whichever file made the node.
  const frames = stacks.map((stack) => dsl.__parcadFrames(stack).filter((frame) => frame.part === undefined));
  const order = ["part.js", ...Object.keys(files).sort()];
  const keyOf = (frame: dsl.FileFrame) => {
    const index = order.indexOf(frame.file);
    return index < 0 ? undefined : index * 1_000_000 + frame.line;
  };
  const everyLine = frames.map((own) => own.map(keyOf).filter((key): key is number => key !== undefined));
  const taken = dsl.__parcadTakeNotes();
  const notes =
    taken.values.length || taken.dropped
      ? { source: "from the script, not measured" as const, values: taken.values, ...(taken.dropped && { dropped: taken.dropped }) }
      : undefined;
  return { graph, source, files, treatments, nodeLines: everyLine, notes, variants: declared, madeAt: frames.map((own) => own[0]) };
}

/** The line of the project that made each node of the graph on screen, or being put there. */
let nodeLines: (dsl.FileFrame | undefined)[] = [];

/** A failure at a line of part.js or of another file of the project, whose tab is then marked. */
function atLine(what: string, e: unknown, source: string): Error {
  const failure = dsl.__parcadFailure(what, e, source);
  S.failedFile.value = failure.file;
  return new Error(failure.message);
}

/** Name the line beside each `node N (label)` in a kernel refusal, and its file when it is not part.js. */
function locateNodes(message: string): string {
  return message.replace(/node (\d+) \(/g, (whole, node: string) => {
    const at = nodeLines[Number(node)];
    if (!at) return whole;
    return at.file === "part.js" ? `node ${node} (line ${at.line}, ` : `node ${node} (line ${at.line} of ${at.file}, `;
  });
}

/** The status line for a build: what it measured, and where it was measured. */
/** Whether the viewport is drawing a build that travelled with the page. */
let showingShipped = false;

const reportOf = (result: Evaluated, measuredMs = 0) => {
  if (result.shipped) return "built before this page was served, rebuilding it here";
  const built = `built in ${result.snapshot.kernel_ms} ms`;
  const next = S.measuring.value[0];
  if (next) return `${built} · ${measuringLabel(next)}`;
  return measuredMs ? `${built} · measured in ${measuredMs} ms` : built;
};

/** What the status line says is being measured. */
function measuringLabel(pending: S.Pending): string {
  switch (pending.field) {
    case "volume_mm3":
      return "measuring the volume";
    case "between_bodies":
      return `measuring body pairs, ${pending.done} of ${pending.of}`;
    case "checks":
      return pending.of === undefined ? "running the part's checks" : `running the part's checks, ${pending.done} of ${pending.of} motion pairs`;
    case "print_check":
      return "running the print check";
  }
}

/** Counts the parts drawn, so a measurement can tell whether its part is still the one on screen. */
let drawings = 0;

/** The build the viewport is drawing of a saved part, and the script it came from. */
let held: { geometry: Geometry; bounds: S.Bounds; source: string; files: Record<string, string>; path: string } | undefined;

/**
 * The viewport's own build of `path`, when it is of exactly the script whose
 * digest is `source`: the open part's thumbnail is then a picture of what is
 * already on screen, where building it again cost a second worker the whole
 * build while the user started editing.
 */
export async function heldBuild(path: string, source: string): Promise<{ geometry: Geometry; bounds: S.Bounds } | undefined> {
  const build = held;
  if (!build || build.path !== path) return undefined;
  const digest = await projectSourceOf(build.source, build.files).catch(() => undefined);
  return digest === source ? build : undefined;
}

function show(result: Evaluated): { geometry: Geometry; bounds: S.Bounds } {
  held = undefined;
  drawings++;
  showingShipped = result.shipped === true;
  const snapshot = result.snapshot;
  S.measuring.value = result.measuring ?? [];
  if (shownPath !== S.openPath.value) {
    // Another part is looked at as a photo too; the bed was the last one's.
    [S.hiddenBodies.value, S.view.value] = [hiddenIn(S.openPath.value), S.printView.peek() ? "model" : S.view.peek()];
    focusBodies([]);
  }
  shownPath = S.openPath.value;
  S.snapshot.value = snapshot;
  const edges = result.edges;
  S.visibleEdges.value = edges;
  S.visibleVertices.value = verticesFromEdges(edges);
  const bounds = boundsOf(snapshot);

  const geometry = geometryOf(result);
  S.viewportRef.current?.setGeometry(geometry, bounds);
  for (const name of S.hiddenBodies.value) S.viewportRef.current?.setBodyHidden(name, true);

  // Frame once, then leave the camera alone — nothing is more irritating than a
  // view that resets itself every time you change a number.
  if (!framed) {
    S.viewportRef.current?.frameAll(bounds);
    framed = true;
  }

  // The plane's travel is the part's own extent, so the section covers exactly
  // the cuts that can show anything and no more.
  S.bounds.value = bounds;

  S.lastFaces.value = result.faces;

  S.linkedEdgeCount.value = edges.filter((edge) => treatmentForEdge(edge)).length;
  S.linkedMethods.value = [
    ...new Set(
      edges
        .map(treatmentForEdge)
        .filter((treatment): treatment is dsl.TreatmentSource => !!treatment)
        .map((treatment) => `.${treatment.source?.method ?? treatment.kind}`),
    ),
  ];
  return { geometry, bounds };
}

// --------------------------------------------------------- treatment targets

/**
 * Exact targets already resolved for the current graph, keyed by node.
 *
 * The cursor preview and the hover tooltip ask the same question of the same
 * node, and the answer costs a worker round trip that rebuilds the treatment's
 * child. Cleared whenever a new graph evaluates.
 */
const resolvedTargets = new Map<number, Promise<TargetPreview>>();

export function resolveTarget(node: number): Promise<TargetPreview> {
  const cached = resolvedTargets.get(node);
  if (cached) return cached;

  const pending = backend
    .inspectEdgeTarget<TargetPreview>(S.lastGraph.value, node)
    .then((preview) => {
      if (preview.node !== node) throw new Error("the worker returned a different treatment");
      return preview;
    });
  // A failed resolve is not cached: the next hover should ask again rather
  // than repeat a stale failure after the model is fixed.
  pending.catch(() => resolvedTargets.delete(node));
  resolvedTargets.set(node, pending);
  return pending;
}

/** Clear an in-flight or displayed source-to-viewport target preview. */
function clearTargetPreview() {
  targetPreviewRequest++;
  S.viewportRef.current?.setTargetPreview([]);
  S.targetPreview.value = undefined;
}

/** Resolve and highlight the treatment call under the editor cursor. */
export async function previewTreatmentAtCursor() {
  const request = ++targetPreviewRequest;
  const editor = S.editor();
  const source = editor.state.doc.toString();
  const treatment =
    source === S.lastSource.value
      ? treatmentAtCursor(editor.state, source, S.lastTreatments.value, editor.state.selection.main.head)
      : undefined;
  if (!treatment || !S.lastGraph.value) {
    if (request === targetPreviewRequest) clearTargetPreview();
    return;
  }

  const method = treatment.source!.method;
  S.viewportRef.current?.setTargetPreview([]);
  S.targetPreview.value = { method, detail: "resolving exact target…", resolved: false };

  try {
    const preview = await resolveTarget(treatment.node);
    if (request !== targetPreviewRequest) return;
    const vertices = preview.vertices ?? [];
    S.viewportRef.current?.setTargetPreview(preview.edges, vertices);
    const entities = [
      vertices.length > 0 && `${vertices.length} selected corner${vertices.length === 1 ? "" : "s"}`,
      `${preview.edges.length} selected edge${preview.edges.length === 1 ? "" : "s"}`,
    ].filter(Boolean);
    S.targetPreview.value = {
      method: vertices.length > 0 ? `${method} input corner and edges` : `${method} input edges`,
      detail: entities.join(" · "),
      resolved: true,
    };
  } catch {
    if (request !== targetPreviewRequest) return;
    clearTargetPreview();
  }
}

// ---------------------------------------------------- source <-> viewport

/** The source call whose exact builder history generated this final edge. */
export function treatmentForEdge(edge: EdgeCurve): dsl.TreatmentSource | undefined {
  return edge.treatment_node === undefined
    ? undefined
    : S.lastTreatments.value.find((treatment) => treatment.node === edge.treatment_node);
}

/** Mark the source call for a final edge without stealing keyboard focus. */
export function highlightTreatmentForEdge(edge: EdgeCurve | undefined) {
  const editor = S.editor();
  const treatment =
    edge && editor.state.doc.toString() === S.lastSource.value ? treatmentForEdge(edge) : undefined;
  if (!treatment && pinnedTreatment) return;
  const range = treatmentRange(treatment);
  editor.dispatch({ effects: setTreatmentHover.of(range) });
  if (range && !rangeIsVisible(range)) {
    editor.dispatch({ effects: EditorView.scrollIntoView(range.from, { y: "center" }) });
  }
}

function rangeIsVisible(range: { from: number; to: number }): boolean {
  const editor = S.editor();
  const start = editor.coordsAtPos(range.from);
  const end = editor.coordsAtPos(range.to);
  const pane = editor.scrollDOM.getBoundingClientRect();
  return !!start && !!end && start.top >= pane.top && end.bottom <= pane.bottom;
}

/** Select and reveal a treatment call after its generated edge is clicked. */
export function focusTreatmentForEdge(edge: EdgeCurve | undefined) {
  const editor = S.editor();
  if (!edge || editor.state.doc.toString() !== S.lastSource.value) {
    clearPinnedTreatment();
    return;
  }
  const treatment = treatmentForEdge(edge);
  const range = treatmentRange(treatment);
  if (!treatment?.source || !range) {
    clearPinnedTreatment();
    return;
  }

  const start = sourceOffset(S.lastSource.value, treatment.source.line, treatment.source.column);
  if (start === undefined) return;
  pinnedTreatment = treatment;
  editor.dispatch({
    selection: { anchor: start, head: start + treatment.source.method.length },
    effects: [setTreatmentHover.of(range), EditorView.scrollIntoView(start, { y: "center" })],
  });
}

export function treatmentRange(treatment: dsl.TreatmentSource | undefined) {
  return treatment?.source
    ? treatmentCallRange(S.editor().state, S.lastSource.value, treatment.source)
    : undefined;
}

function clearPinnedTreatment() {
  pinnedTreatment = undefined;
  S.editor().dispatch({ effects: setTreatmentHover.of(undefined) });
}

/** Forget everything about the caret's treatment; a keystroke invalidated it. */
export function forgetTreatmentPreview() {
  clearTargetPreview();
  pinnedTreatment = undefined;
}

// ------------------------------------------------------------- selectors

export function directionLabel(direction: [number, number, number]): string {
  const components = direction.map(Math.abs);
  const index = components.indexOf(Math.max(...components));
  return `|${["X", "Y", "Z"][index]}`;
}

/**
 * Derive the shortest `>X`, `<Y`, `|Z` conjunction that identifies this
 * currently visible edge.
 */
export function suggestEdgeSelector(edge: EdgeCurve, all: EdgeCurve[]): string | undefined {
  return shortestUniqueSelector(edge, all, (e) => e.center, 1e-4, {
    of: (e) => (e.direction ? alignedAxis(e.direction) : undefined),
    matches: (candidate, axis) =>
      candidate.direction !== null && Math.abs(candidate.direction[axis]) >= ALIGNED,
  });
}

/** How square to an axis a direction must be before it is called that axis. */
const ALIGNED = 0.999;

function alignedAxis(direction: [number, number, number]): string | undefined {
  const components = direction.map(Math.abs);
  const axis = components.indexOf(Math.max(...components));
  return components[axis] >= ALIGNED ? `|${["X", "Y", "Z"][axis]}` : undefined;
}

// ------------------------------------------------------------------ errors

export function showError(e: unknown) {
  S.errorText.value = e instanceof Error ? e.message : String(e);
  // Leave the last good geometry on screen. A broken edit mid-typing should not
  // blank the viewport — but only while that geometry is still this part's.
  // Once another part is open, the solid and every measurement beside it
  // describe something the titlebar is no longer naming, and a stale volume
  // presented under a new name is the confident wrong answer this project
  // refuses to give.
  if (shownPath !== S.openPath.value) discardShownPart();
}

/** Drop the rendered part and everything measured from it. */
function discardShownPart() {
  shownPath = undefined;
  drawings++;
  S.snapshot.value = undefined;
  S.measuring.value = [];
  S.lastGraph.value = null;
  S.lastVariant.value = undefined;
  S.lastSource.value = "";
  S.lastTreatments.value = [];
  S.visibleEdges.value = [];
  S.visibleVertices.value = [];
  S.lastFaces.value = undefined;
  S.hoveredFace.value = undefined;
  S.hoveredEdge.value = undefined;
  S.selectedEdge.value = undefined;
  S.hoveredVertex.value = undefined;
  S.selectedVertex.value = undefined;
  S.bounds.value = undefined;
  S.linkedEdgeCount.value = 0;
  S.linkedMethods.value = [];
  resolvedTargets.clear();
  S.viewportRef.current?.clearPart();
}

export function clearError() {
  S.errorText.value = "";
}

// ---------------------------------------------------------------- MCP status

/**
 * Whether a model is on the third transport, refreshed on a timer.
 *
 * An agent reaches the same `service.rs` this window does and writes to the
 * same project folder, and nothing on screen would otherwise say so: the part
 * you are looking at can be replaced under you by a caller you cannot see.
 *
 * Everything shown is measured — a request that arrived, a tool that was
 * called — which is why an idle client is reported with the age of its last
 * call rather than as a flat "connected". A client that was killed cannot say
 * goodbye, and claiming it is still there would be the confident wrong answer
 * this codebase refuses everywhere else.
 */
const MCP_POLL_MS = 4000;

export function watchMcp(): () => void {
  const poll = async () => {
    try {
      S.mcp.value = await backend.mcpStatus();
    } catch {
      // The host answers this window's every other call too, so a failure here
      // is not an MCP fact and must not be shown as one.
      S.mcp.value = undefined;
    }
  };
  void poll();
  const handle = window.setInterval(poll, MCP_POLL_MS);
  return () => window.clearInterval(handle);
}

// ------------------------------------------------------------ agents in a tab

/**
 * The relay ParCAD web opens itself to agents through. Set when the site is
 * built; without one the connect panel says there is none.
 */
export const RELAY: string | undefined = import.meta.env.VITE_PARCAD_RELAY || undefined;
const AGENT_KEY = "parcad.agents.key";
const AGENT_OPEN = "parcad.agents.open";

/** This browser's key for its link, made on first use. The link is derived from it. */
function agentKey(): string {
  const kept = stored(AGENT_KEY);
  if (kept) return kept;
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  const key = btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  store(AGENT_KEY, key);
  return key;
}

/** Follow the tab's link, and reopen it on a later visit if it was left open. */
export function watchAgentLink(): () => void {
  if (!backend.mcpThroughRelay) return () => {};
  const stopLink = backend.watchAgentLink((link) => (S.agentLink.value = link));
  // The chip's poll is seconds apart; an agent's call is news now.
  const stopRequests = backend.watchAgentRequests(() => {
    void backend.mcpStatus().then((status) => (S.mcp.value = status)).catch(() => {});
  });
  if (RELAY && stored(AGENT_OPEN) === "1") void openToAgents();
  return () => {
    stopLink();
    stopRequests();
  };
}

export async function openToAgents(): Promise<void> {
  if (!RELAY) return;
  store(AGENT_OPEN, "1");
  await backend.openToAgents(RELAY, agentKey());
}

export async function closeToAgents(): Promise<void> {
  store(AGENT_OPEN, null);
  await backend.openToAgents(null, agentKey());
}

/** Retire the link: whoever had the old one can no longer reach this tab. */
export async function renewAgentLink(): Promise<void> {
  store(AGENT_KEY, null);
  if (stored(AGENT_OPEN) === "1") await openToAgents();
}

// ------------------------------------------------------------ updates

const UPDATE_POLL_MS = 6 * 60 * 60 * 1000;

/** Look for a newer app now and every few hours; a failed check stays quiet until the next. */
export function watchUpdates(): () => void {
  const poll = async () => {
    try {
      const found = await backend.checkForUpdate();
      if (found && found.version !== dismissedUpdate) S.update.value = found;
    } catch (e) {
      console.warn("parcad:", e);
    }
  };
  void poll();
  const handle = window.setInterval(poll, UPDATE_POLL_MS);
  return () => window.clearInterval(handle);
}

let dismissedUpdate: string | undefined;

/** Hide the prompt for this version until the app next starts. */
export function dismissUpdate(): void {
  dismissedUpdate = S.update.value?.version;
  S.update.value = undefined;
}

// ------------------------------------------------------------ the kernel

/** Follow a kernel that arrives over the network; a no-op when there is a host. */
export function watchKernel(): () => void {
  const stopLoad = backend.watchKernelLoad((load) => {
    S.kernelLoad.value = load.phase === "ready" ? undefined : load;
  });
  // A build that travelled with the page is replaced by this tab's own, unless
  // the reader has moved on to something else in the meantime.
  const stopRebuild = backend.watchFirstRebuild((evaluated) => {
    const result = evaluated as Evaluated;
    if (!showingShipped) return;
    show(result);
    S.setStatus(reportOf(result));
  });
  return () => {
    stopLoad();
    stopRebuild();
  };
}

// --------------------------------------------------------------- the part

/** Re-read the project folder without opening anything. */
export async function reloadProjects() {
  S.projects.value = describeProjects(await backend.listProjects());
  return S.projects.value;
}

/** The title the manifest gives a part, or its file name. */
export function titleFor(path: string): string {
  return partAt(S.projects.value?.tree ?? [], path)?.title ?? projectLabel(path);
}

/**
 * Load a part into the editor, replacing whatever is there.
 *
 * Opening the part that is *already* open, unmodified, does nothing — and that
 * is a correctness rule rather than an optimisation. The dispatch below throws
 * the document away and puts an identical one back, which costs an undo entry,
 * a re-evaluation, a re-framed camera and a full rebuild of the viewport's edge
 * lines. For a moment there is no pickable geometry, so a pointer already
 * resting on an edge is hovering nothing. `bracket.e2e.mjs` fails on exactly
 * that, and it is right to: re-opening a file you are already looking at should
 * not make the thing under your cursor disappear.
 *
 * A part whose text differs — unsaved edits, or a file changed underneath — is
 * still reloaded, because there the dispatch is the point.
 */
export async function openProject(path: string) {
  if (path !== S.openPath.value) {
    variants.forgetPart();
    S.savedHereOnly.value = false;
    S.cameAlong.value = 0;
  }
  const { script: source, files } = await backend.readProjectFiles(path);
  if (path === S.openPath.value && projectFiles.partText() === source && projectFiles.sameFiles(projectFiles.moduleTexts(), files)) {
    clearError();
    return;
  }

  // part.js is shown before it is replaced. Loading a part is not an edit of
  // it: an undo right after would empty the document, and the save on blur
  // would then write an empty part.js.
  projectFiles.show(projectFiles.ENTRY);
  const editor = S.editor();
  editor.dispatch({
    changes: { from: 0, to: editor.state.doc.length, insert: source },
    annotations: Transaction.addToHistory.of(false),
  });
  if (path !== S.openPath.peek()) openedHere = path;
  S.openPath.value = path;
  S.savedSource.value = source;
  S.docSource.value = source;
  projectFiles.load(files);
  framed = false;
  clearError();
}

/**
 * Bring the open part level with what the host has saved.
 *
 * An agent's edit_part writes the file and then lands in the editor as an
 * edit, so the window would call text that is already on disk unsaved. And it
 * lands there only while the session is on this part: with another window on
 * another part, or a stream a phone's sleep cut, the file moves on and the
 * view stays. An editor with nothing unsaved takes the saved text, as an edit;
 * a keystroke since the question was asked leaves it as it is.
 */
export async function settleSaved(): Promise<void> {
  const path = S.openPath.peek();
  if (!path) return;
  const before = { source: S.savedSource.peek(), files: S.savedFiles.peek() };
  const { script: source, files } = await backend.readProjectFiles(path);
  if (S.openPath.peek() !== path) return;
  const clean = !S.isDirty.peek();
  // Another answer, or a save, landed first: which of the two is newer only the host can say.
  if (clean && (S.savedSource.peek() !== before.source || S.savedFiles.peek() !== before.files)) return settleSaved();
  if (clean && (source !== before.source || !projectFiles.sameFiles(before.files, files))) {
    S.savedSource.value = source;
    if (!projectFiles.sameFiles(before.files, files)) projectFiles.applyRemote(files);
    projectFiles.markSaved(files);
    if (!projectFiles.takePart(source)) schedule();
    return;
  }
  if (projectFiles.partText() === source) S.savedSource.value = source;
  const held = projectFiles.moduleTexts();
  const settled = { ...S.savedFiles.peek() };
  for (const [file, text] of Object.entries(files)) if (held[file] === text) settled[file] = text;
  S.savedFiles.value = settled;
}

/**
 * The part on screen, saved and held by the session, for a request that is
 * about it: the part a person is looking at is the one that gets changed, and
 * every edit of it comes back here.
 */
export async function holdOpenPart(): Promise<string | undefined> {
  if (S.isDirty.peek()) await saveOpenPart();
  else await settleSaved().catch(() => {});
  const path = S.openPath.peek();
  if (!path) return undefined;
  const held = await backend.pushSession(path, projectFiles.partText(), viewerId, null, projectFiles.moduleTexts()).catch(() => undefined);
  if (held) sessionRevision = Math.max(sessionRevision ?? 0, held.revision);
  return path;
}

/**
 * Write the part, and the two files that describe it, together.
 *
 * The description is built from the *measured* report rather than from the
 * script, and says which kernel measured it — a README claiming dimensions
 * nobody evaluated is the confident wrong answer this project refuses. If the
 * current source has not evaluated cleanly, the script is still saved and the
 * description is left alone rather than being rewritten from stale numbers.
 *
 * The script is run through Prettier first, as one undo step in the editor. A
 * script that does not parse is saved as typed.
 */
export async function saveOpenPart() {
  const path = S.openPath.value;
  if (!path) return;
  const editor = S.editor();
  const shown = S.activeFile.peek();
  const typed = editor.state.doc.toString();
  const part = projectFiles.partText();
  // Measured against the text as typed: formatting leaves the syntax tree, and so the part, as it was.
  // A description written while body pairs are still being measured would read as having none.
  // And it describes the part as it opens, whichever variant is on screen.
  const opens = variants.declared.value ? variants.known.value.get(variants.declared.value.default) : undefined;
  const measured = variants.declared.value ? (opens && "snapshot" in opens ? opens.snapshot : undefined) : S.measuring.value.length ? undefined : S.snapshot.value;
  const clean = part === S.lastSource.value && measured !== undefined;

  S.setStatus("saving", "busy");
  saving = true;
  try {
    // The shown file is formatted, as one undo step; the others are saved as they are.
    const formatted = await formatSource(typed, editor.state.selection.main.head);
    const text = formatted?.source ?? typed;
    // Only onto the text it was formatted from: a keystroke or another part opened meanwhile wins.
    if (formatted && text !== typed && S.openPath.value === path && S.activeFile.peek() === shown && editor.state.doc.toString() === typed) {
      editor.dispatch({
        changes: projectFiles.differingSpan(typed, text),
        selection: { anchor: formatted.cursor },
        annotations: isolateHistory.of("full"),
      });
    }
    const source = shown === projectFiles.ENTRY ? text : part;
    const modules = projectFiles.moduleTexts();
    if (shown !== projectFiles.ENTRY) modules[shown] = text;
    const changed = Object.fromEntries(Object.entries(modules).filter(([file, body]) => S.savedFiles.peek()[file] !== body));
    await backend.saveProject(path, source, {
      readme: clean ? readmeFor(path, source, measured) : undefined,
      files: changed,
      removed: S.removedFiles.peek(),
    });
    if (S.openPath.value === path) {
      S.savedSource.value = source;
      projectFiles.markSaved(modules);
    }
    await reloadProjects();
    S.setStatus(clean ? "saved" : "saved — description left as it was");
    S.savedHereOnly.value = backend.accountDoor !== null && !backend.accountDoor.signedIn;
  } catch (e) {
    showError(e);
    S.setStatus("could not save", "failed");
  } finally {
    saving = false;
  }
}

/** Save when the editor loses focus, as an editor set to save on focus change does — only if there is something to save. */
export function saveOnBlur() {
  if (!saving && S.isDirty.peek()) void saveOpenPart();
}

/** What a reader of the folder finds beside the script. */
function readmeFor(path: string, source: string, snapshot: S.EvaluationSnapshot): string {
  const [sx, sy, sz] = snapshot.size;
  // The author's own opening comment says what the part is for; nothing
  // generated here could say it better. Only the *leading* block: comments
  // further down explain one step and read as non-sequitur out of context.
  const intro: string[] = [];
  for (const line of source.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed && intro.length === 0) continue;
    if (!trimmed.startsWith("//")) break;
    intro.push(trimmed.replace(/^\/+\s?/, ""));
  }

  return [
    `# ${titleFor(path)}`,
    "",
    ...(intro.length ? [intro.join("\n"), ""] : []),
    "## Measured",
    "",
    `- **${fmt(sx)} × ${fmt(sy)} × ${fmt(sz)} mm**`,
    snapshot.volume_mm3 !== undefined
      ? `- volume ${fmt(snapshot.volume_mm3)} mm³, area ${fmt(snapshot.area_mm2)} mm²`
      : `- a surface of ${fmt(snapshot.area_mm2)} mm², no volume`,
    ...(snapshot.surface
      ? [
          snapshot.surface.open
            ? `- open along ${fmt(snapshot.surface.free_edge_length_mm)} mm of free edge in ${snapshot.surface.boundary_loops} loop(s)`
            : "- a closed surface, not yet a solid",
        ]
      : []),
    ...(snapshot.thickened_mm
      ? [`- thickened ${fmt(snapshot.thickened_mm.min)} to ${fmt(snapshot.thickened_mm.max)} mm, measured square to the surface`]
      : []),
    ...(snapshot.faces !== undefined
      ? [`- ${snapshot.faces} faces, ${snapshot.topological_edges} edges`]
      : []),
    `- mesh ${snapshot.triangles.toLocaleString()} triangles` +
      (snapshot.watertight === undefined
        ? ""
        : snapshot.watertight
          ? ", watertight"
          : `, NOT watertight — ${snapshot.non_manifold_edges} bad edges`) +
      (snapshot.bodies > (snapshot.named_bodies?.length ?? 1)
        ? `, ${snapshot.bodies} SEPARATE BODIES`
        : ""),
    ...(snapshot.named_bodies ?? []).map(
      (body) =>
        `- body ${body.name}: ${body.volume_mm3 !== undefined ? `${fmt(body.volume_mm3)} mm³` : "a surface"}, ${body.faces} faces` +
        (body.pieces > 1 ? `, in ${body.pieces} PIECES` : ""),
    ),
    ...(snapshot.between_bodies ?? []).map((pair) => {
      if (pair.verdict === "interfering") {
        const deep = pair.depth_mm !== undefined ? `, ${fmt(pair.depth_mm)} mm deep` : "";
        return `- ${pair.a} and ${pair.b}: interfering, ${fmt(pair.interference_mm3)} mm³ shared${deep}`;
      }
      if (pair.verdict === "touching" && pair.contact_mm2 !== undefined) {
        const patches = pair.contact_patches ?? 0;
        return (
          `- ${pair.a} and ${pair.b}: touching over ${fmt(pair.contact_mm2)} mm² ` +
          `in ${patches} ${patches === 1 ? "patch" : "patches"}` +
          (pair.gap_mm !== undefined ? `, ${fmt(pair.gap_mm)} mm apart beside it` : "")
        );
      }
      const by =
        pair.clearance_mm !== undefined
          ? ` by ${fmt(pair.clearance_mm)} mm`
          : pair.clearance_at_least_mm !== undefined
            ? ` by at least ${fmt(pair.clearance_at_least_mm)} mm`
            : "";
      return `- ${pair.a} and ${pair.b}: ${pair.verdict}${by}`;
    }),
    ...(snapshot.brief?.envelope
      ? [
          `- ${snapshot.brief.envelope.given.map(fmt).join(" × ")} mm envelope: ` +
            (snapshot.brief.envelope.fits
              ? "fits"
              : `OVER by ${fmt(snapshot.brief.envelope.over_mm ?? 0)} mm along ${snapshot.brief.envelope.on}`),
        ]
      : []),
    ...(snapshot.stands_on
      ? [
          `- stands on ${fmt(snapshot.stands_on.area_mm2)} mm² in ${snapshot.stands_on.patches} ` +
            `${snapshot.stands_on.patches === 1 ? "patch" : "patches"} at z = ${fmt(snapshot.stands_on.z_mm)}`,
        ]
      : []),
    ...(snapshot.tags.length ? [`- tags: ${snapshot.tags.join(", ")}`] : []),
    "",
    "Measured by the exact B-rep kernel when this part was last saved, not read off the " +
      "script. `part.js` beside this file is the source and the only thing here " +
      "that is authoritative — rebuild it rather than trusting these numbers if " +
      "it has been edited since.",
    "",
  ].join("\n");
}

export const fmt = (v: number) =>
  Math.abs(v) >= 1000 ? v.toFixed(0) : v.toFixed(2).replace(/\.00$/, "");

// -------------------------------------------------------------- exporting

const EXPORTERS = { "3mf": backend.export3mf, stl: backend.exportStl, step: backend.exportStep };

/**
 * Write one of the files, and report where it went: the geometry on screen,
 * called by the variant that was built as, whichever one was pressed since.
 */
export async function runExport(format: keyof typeof EXPORTERS) {
  const graph = S.lastGraph.value;
  const of = S.lastVariant.value;
  if (!graph) return;
  S.setStatus(`exporting ${format.toUpperCase()}`, "busy");
  try {
    const project = S.openPath.value;
    const name = await EXPORTERS[format](graph, project, of?.opens === false ? of.name : undefined);
    // The whole path, not the file name. On the desktop it is where the file
    // actually is, and the file manager has just been opened on it; saying only
    // "exported part.stl" is what made the old export impossible to find.
    const ahead = variants.shown.peek();
    S.setStatus(of && ahead !== undefined && ahead !== of.name ? `exported ${name}, which is ${of.name}: ${ahead} is not on screen yet` : `exported ${name}`);
    clearError();
  } catch (err) {
    showError(err);
    S.setStatus("export failed", "failed");
  }
}

/**
 * Photograph the part on screen from where the camera looks, in the studio,
 * each body in what its script says it is made of.
 */
export async function runPhoto() {
  const graph = S.lastGraph.value;
  const viewport = S.viewportRef.current;
  if (!graph || !viewport) return;
  const looking = viewport.lookingFrom();
  // A camera below the floor would photograph the floor's underside (MIN_ELEVATION_DEG in parcad-photo).
  const view = { azimuthDeg: looking.azimuthDeg, elevationDeg: Math.min(89, Math.max(2, looking.elevationDeg)) };
  const leaf = S.openPath.value?.split("/").pop()?.replace(/\.(parcad|js)$/, "") || "part";
  S.setStatus("taking a photo", "busy");
  try {
    const name = await backend.photograph(graph, view, `${leaf}-photo`);
    S.setStatus(`photo saved as ${name}`);
    clearError();
  } catch (err) {
    showError(err);
    S.setStatus("photo failed", "failed");
  }
}

/**
 * Hand the open part's source to the user's own editor./**
 * Hand the open part's source to the user's own editor.
 *
 * The file on disk is what opens, so a window with unsaved changes says so
 * rather than quietly saving: ⌘S is the user's decision, and an "open" button
 * that writes the file would make it ours.
 */
export async function openSourceInEditor() {
  const project = S.openPath.value;
  if (!project) return;
  S.setStatus("opening", "busy");
  try {
    const opened = await backend.openProjectSource(project);
    // What opened it, because the user did not choose it here: an editor found
    // on PATH is a guess until it is named.
    const where = `opened ${opened.path} in ${opened.opened_with}`;
    S.setStatus(S.isDirty.value ? `${where} — unsaved edits are still here` : where);
    clearError();
  } catch (err) {
    showError(err);
    S.setStatus("could not open the file", "failed");
  }
}

/**
 * Show or hide the source.
 *
 * CodeMirror measures nothing while it is `display: none`, and comes back
 * believing the viewport it last saw. Telling it to measure on the frame after
 * it reappears is what stops the first click landing on the wrong line.
 */
/** Show the parts sidebar and give its search the keys; asked again while shown, it only refocuses. */
export function showParts() {
  S.browserOpen.value = true;
  S.sidebarTab.value = "parts";
  S.browserAsked.value++;
}

/** The open part's bodies and features in the sidebar, which is where it goes once a part is chosen. */
export function showPartTree() {
  S.browserOpen.value = true;
  S.sidebarTab.value = "part";
}

/** A part was chosen from the list: on to its tree, or in a narrow window, where the sidebar covers the part, to the part. */
export function leavePartsList() {
  if (S.narrow.peek()) S.browserOpen.value = false;
  else showPartTree();
}

/** Bring the assistant's tab in front, wherever the window was. */
export function showAssistant() {
  showCode(true);
  S.chooseEditorTab("assistant");
}

/**
 * Hide named bodies from the view, or show them again, and remember it: in the
 * part's `parcad.json`, so the view travels with the folder, or for a loose
 * `.js`, which has no folder, in this browser.
 */
export function setBodiesHidden(names: readonly string[], hidden: boolean) {
  const next = new Set(S.hiddenBodies.peek());
  names.forEach((name) => (hidden ? next.add(name) : next.delete(name)));
  S.hiddenBodies.value = next;
  names.forEach((name) => S.viewportRef.current?.setBodyHidden(name, hidden));
  const path = S.openPath.peek();
  if (!path) return;
  const bodies = [...next];
  const part = partAt(S.projects.peek()?.tree ?? [], path);
  if (!part?.bundle) {
    store(hiddenKey(path), bodies.length ? JSON.stringify(bodies) : null);
    return;
  }
  part.hidden = bodies;
  backend.setHiddenBodies(path, bodies).catch((e) => S.setStatus(`not remembered: ${e instanceof Error ? e.message : e}`, "failed"));
}

const hiddenKey = (path: string) => `parcad.hidden.${path}`;

/** The bodies hidden in this part when it was last looked at. */
function hiddenIn(path: string | undefined): Set<string> {
  if (!path) return new Set();
  const part = partAt(S.projects.peek()?.tree ?? [], path);
  if (part?.bundle) return new Set(part.hidden ?? []);
  try {
    const names: unknown = JSON.parse(stored(hiddenKey(path)) ?? "[]");
    return new Set(Array.isArray(names) ? names.filter((n): n is string => typeof n === "string") : []);
  } catch {
    return new Set();
  }
}

/** Draw these bodies as they are and the rest faint, while the pointer is on something naming them. */
export function focusBodies(names: readonly string[]) {
  S.focusedBodies.value = names;
  S.viewportRef.current?.setBodyFocus(names);
}

/**
 * Put the caret on the line that writes `needle`, scrolled into view, and show
 * the code to do it. Navigation only: nothing is edited, so a guess that lands
 * on the wrong line costs a glance.
 */
export function revealInCode(find: (source: string) => number | undefined) {
  const view = S.editorRef.current;
  if (!view) return;
  const at = find(view.state.doc.toString());
  if (at === undefined) return;
  showCode(true);
  S.editorTab.value = "code";
  view.dispatch({ selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: "center" }) });
  view.focus();
}

export function showCode(visible: boolean) {
  S.codeVisible.value = visible;
  if (visible) requestAnimationFrame(() => S.editorRef.current?.requestMeasure());
}

// ------------------------------------------------------------- live session

/**
 * This window's identity in the shared session, minted fresh per load.
 *
 * Its one job is to break the echo loop: every change this window pushes
 * carries it, and the handler below drops any broadcast carrying it back. Two
 * tabs and the desktop window each apply the others' changes and never their
 * own reflection. An agent's edits carry "agent", which no window owns, so
 * they are applied everywhere — which is the point of the session.
 *
 * Not `crypto.randomUUID()`: that only exists in a secure context, and whether
 * a Tauri webview's origin counts as one is a platform detail this constant
 * must not depend on. A module-level throw here would take the whole editor
 * down, in the desktop window only, with nothing on screen to say why.
 */
const viewerId = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;

/** The newest session revision this window has seen; a push says it built on it. */
let sessionRevision: number | null = null;

/** A part opened in this window that the session has not been told of yet. */
let openedHere: string | undefined;

/**
 * What this window last reported showing, sent again every 10 s while the
 * page is alive: the host marks a window silent for 30 s `stale` and forgets
 * one silent for 300 s, so a window that is merely idle has to keep saying it
 * is there. A background tab's timers are throttled, and a tab the user is
 * not looking at going stale is the right reading.
 */
let lastReport: Shown | undefined;
const HEARTBEAT_MS = 10_000;

function report(shown: Shown): void {
  lastReport = shown;
  void backend.reportShown(shown).catch(() => {});
}

setInterval(() => {
  if (lastReport) void backend.reportShown(lastReport).catch(() => {});
}, HEARTBEAT_MS);

export function subscribeSession(): void {
  backend.subscribeSession(viewerId, (session) => {
    sessionRevision = Math.max(sessionRevision ?? 0, session.revision);
    if (session.origin === viewerId) return;

    const opened = (session.name ?? undefined) !== S.openPath.value;
    if (opened) {
      openedHere = undefined;
      variants.forgetPart();
      projectFiles.show(projectFiles.ENTRY);
      S.openPath.value = session.name ?? undefined;
      // A name change means someone opened a project, so the script beside it
      // is what the disk had at that moment — the saved text, not a dirty edit.
      S.savedSource.value = session.script;
      framed = false;
      clearError();
    }
    const files = session.files ?? {};
    if (opened) projectFiles.load(files);
    else if (!projectFiles.sameFiles(projectFiles.moduleTexts(), files)) projectFiles.applyRemote(files);
    if (session.from_disk && !opened) {
      // The part on screen opened again, from a disk that changed under it: what arrives is saved.
      S.savedSource.value = session.script;
      projectFiles.markSaved(files);
    }

    if (!projectFiles.takePart(session.script, opened)) {
      // Same text: a different part of the same source, or a caller asking every
      // window to evaluate again. Either way the report has to name this revision.
      schedule();
    }
  });
}

/**
 * Fill the titlebar and open a part.
 *
 * Evaluation is deliberately not started before this resolves: running the
 * empty document would report "the script must return a shape", which is true
 * and useless as a first impression.
 */
/** The open part as the editor holds it, saved or not: what a sign-in takes along. */
export function typedPart(): { name: string; script: string } | undefined {
  const name = S.openPath.peek();
  return name ? { name, script: projectFiles.partText() } : undefined;
}

/**
 * Leave for the account's sign-in page, taking the open part along.
 *
 * Saved first, so the browser keeps what it had as well: the page loads again
 * on the way back, and nobody pressing "Sign in" has agreed to lose an edit.
 * From a sign-in that ended, the part is the account's and what was typed
 * comes back into it. `ask` is a request typed for the assistant, which the
 * page that returns builds.
 */
export async function signInToAccount(ask?: string) {
  const door = backend.accountDoor;
  if (!door) return;
  S.setStatus("opening the sign-in", "busy");
  try {
    if (!door.signedIn && S.isDirty.peek()) await saveOpenPart();
    await door.signIn({ as: door.signedIn ? "edits" : "copy", open: typedPart(), ask });
  } catch (e) {
    showError(e);
    S.setStatus("could not sign in", "failed");
  }
}

/** Sign out of the account, with the open part saved there first, and load the browser's own parts. */
export async function signOutOfAccount() {
  const door = backend.accountDoor;
  if (!door) return;
  if (S.isDirty.peek()) {
    await saveOpenPart();
    // What could not be saved would be gone with the reload; `saveOpenPart` has said why.
    if (S.isDirty.peek()) return;
  }
  await door.signOut();
}

export async function start() {
  S.setStatus("loading projects", "busy");
  let projects;
  let brought: backend.Brought | undefined;
  let notBrought: unknown;
  try {
    brought = await backend.broughtParts().catch((e) => void (notBrought = e));
    projects = await reloadProjects();
  } catch (e) {
    showError(e);
    S.setStatus("failed", "failed");
    return;
  }

  if (!projects.initial) {
    S.setStatus("no projects");
    showError(
      new Error(
        `parcad's project folder is empty:\n  ${projects.directory}\n` +
          "Use New part in the picker, or put a .js file in that folder.",
      ),
    );
    return;
  }

  // Follow the session when it has a part open: a reloaded window that opened
  // its own default would push that name and move every other window off it.
  const session = await backend.getSession().catch(() => undefined);
  const current = projects.parts.some((part) => part.path === session?.name);
  // A part that came through a sign-in is what its owner is waiting to see, ahead of what the session last showed.
  const arrived = brought?.path && projects.parts.some((part) => part.path === brought.path) ? brought : undefined;
  const opened = arrived?.path ?? (current && session?.name ? session.name : projects.initial);
  await openProject(opened);
  const editor = S.editor();
  const type = (script: string) => {
    if (editor.state.doc.toString() !== script) {
      editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: script } });
    }
  };
  if (current && session && session.name === opened) {
    sessionRevision = session.revision;
    type(session.script);
    if (session.files && !projectFiles.sameFiles(projectFiles.moduleTexts(), session.files)) projectFiles.applyRemote(session.files);
  }
  if (arrived?.typed !== undefined) type(arrived.typed);
  await run();
  // After the build, which would otherwise clear it: the window works, and one part did not arrive.
  S.cameAlong.value = brought?.count ?? 0;
  const short = notBrought ?? (brought?.left && new Error(brought.left));
  if (short) showError(short);
}
