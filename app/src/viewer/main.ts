/**
 * The part inside a chat: an MCP App view, rendered by the client in a
 * sandboxed iframe beside an `open_project` call.
 *
 * The client hands this page the call's result, which carries the part's
 * mesh in `_meta`; a result that arrives without it (a chat reloaded from
 * history) names the project, and the page asks the server for its mesh
 * through `view_part`, a tool only the page can call. Either way it is drawn
 * with the window's own viewport. No network: every byte arrives through the
 * client, which is all the iframe's default policy allows.
 */

import { App, type McpUiDisplayMode } from "@modelcontextprotocol/ext-apps/app-with-deps";
import { decompress } from "fzstd";

import "../style.css";
import { slidersOf, travelPoses } from "../motion";
import type { EvaluationSnapshot, FaceSummary, Pending } from "../state";
import { bodySpans, VIEWS, Viewport, type EdgeCurve, type FaceMaterial, type FaceRun } from "../viewport";
import { frameResized, mountControls, setDisplayMode, showPart } from "./controls";
import { clickFace, heard, markOn, mountMarks } from "./marks";
import { count, reportWith } from "./tally";

/** Defined by the Draco decoder script vite.viewer.config.ts loads ahead of this one. */
declare const DracoDecoderModule: (options: object) => Promise<Draco>;

// The decoder's own API, as much of it as this page calls.
interface Draco {
  DecoderBuffer: new () => { Init(data: Int8Array, length: number): void };
  Decoder: new () => DracoDecoder;
  Mesh: new () => { num_points(): number; num_faces(): number };
  POSITION: number;
  NORMAL: number;
  GENERIC: number;
  DT_FLOAT32: number;
  DT_UINT32: number;
  HEAPF32: Float32Array;
  HEAPU32: Uint32Array;
  _malloc(bytes: number): number;
  _free(pointer: number): void;
  destroy(object: unknown): void;
}
interface DracoDecoder {
  DecodeBufferToMesh(buffer: unknown, mesh: unknown): { ok(): boolean; error_msg(): string };
  GetAttributeId(mesh: unknown, kind: number): number;
  GetAttribute(mesh: unknown, id: number): unknown;
  GetAttributeDataArrayForAllPoints(mesh: unknown, attribute: unknown, type: number, bytes: number, pointer: number): boolean;
  GetTrianglesUInt32Array(mesh: unknown, bytes: number, pointer: number): boolean;
}

/** What `view_part` packs beside the mesh: the window's reply, less its arrays. */
interface ViewedHeader {
  edges: EdgeCurve[];
  /** By kernel face number; `body` names the face's body in a part of several. */
  faces?: (FaceSummary & { material?: FaceMaterial })[];
  snapshot: EvaluationSnapshot;
  /** What the snapshot does not say yet: a part drawn before it was measured has only its mesh's volume. */
  measuring?: Pending[];
}

const status = document.getElementById("status")!;
const loading = document.getElementById("loading")!;
const loadingText = document.getElementById("loading-text")!;
const spinner = document.getElementById("spinner")!;
// The window's own scene, so a part in a chat looks as it does in ParCAD.
const viewport = new Viewport(document.getElementById("viewport")!, { onFaceClick: clickFace }, true);
// Handle for poking at the scene from the console, as the window has.
(window as unknown as Record<string, unknown>).__viewport = viewport;
const draco = DracoDecoderModule({});
/** What `view_part` builds from: the project opened, or a script when the reply carried one. */
type Source = { project: string } | { script: string };
/** The part as open_project's `_meta` and `view_part` both carry it, or why it did not build. */
interface Packed {
  format?: string;
  header?: string;
  draco?: string;
  script_sha256?: string;
  error?: string;
}
/** open_project's reply, as much of it as this page reads. */
interface Opened {
  name?: unknown;
  script?: unknown;
  viewers?: unknown;
}
let shown: string | undefined;
/** The project `open_project` was called with, for a result that arrives without its structured half. */
let requested: string | undefined;
/** The part this card is for, as the reply or the call named it. */
let named: string | undefined;

function bytesOf(base64: string): Uint8Array {
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
}

/**
 * The mesh `view_part` encoded: positions, normals, and each vertex's kernel
 * face number, which Draco carries while it reorders the triangles. The
 * triangles are put back in runs by face, which is what the viewport picks and
 * colours by, and the faces in runs by `rank` — their body — so each body's
 * triangles are one span.
 */
async function decodeMesh(bytes: Uint8Array, rank: (face: number) => number) {
  const d = await draco;
  const buffer = new d.DecoderBuffer();
  const decoder = new d.Decoder();
  const mesh = new d.Mesh();
  try {
    buffer.Init(new Int8Array(bytes.buffer, bytes.byteOffset, bytes.length), bytes.length);
    const decoded = decoder.DecodeBufferToMesh(buffer, mesh);
    if (!decoded.ok()) throw new Error(`the part's mesh did not decode: ${decoded.error_msg()}`);
    const points = mesh.num_points();
    const triangles = mesh.num_faces();
    const copy = <T extends Float32Array | Uint32Array>(heap: () => T, count: number, fill: (pointer: number, bytes: number) => boolean): T => {
      const bytes = count * 4;
      const pointer = d._malloc(bytes);
      try {
        if (!fill(pointer, bytes)) throw new Error("the part's mesh is missing an attribute");
        return heap().slice(pointer / 4, pointer / 4 + count) as T;
      } finally {
        d._free(pointer);
      }
    };
    const attribute = (kind: number, type: number, heap: () => Float32Array | Uint32Array, components: number) => {
      const found = decoder.GetAttribute(mesh, decoder.GetAttributeId(mesh, kind));
      return copy(heap, points * components, (p, n) => decoder.GetAttributeDataArrayForAllPoints(mesh, found, type, n, p));
    };
    const positions = attribute(d.POSITION, d.DT_FLOAT32, () => d.HEAPF32, 3) as Float32Array;
    const normals = attribute(d.NORMAL, d.DT_FLOAT32, () => d.HEAPF32, 3) as Float32Array;
    const faceOf = attribute(d.GENERIC, d.DT_UINT32, () => d.HEAPU32, 1) as Uint32Array;
    const decodedIndices = copy(() => d.HEAPU32, triangles * 3, (p, n) => decoder.GetTrianglesUInt32Array(mesh, n, p));

    const order = Array.from({ length: triangles }, (_, t) => t).sort((a, b) => {
      const faceA = faceOf[decodedIndices[a * 3]];
      const faceB = faceOf[decodedIndices[b * 3]];
      return rank(faceA) - rank(faceB) || faceA - faceB;
    });
    const indices = new Uint32Array(triangles * 3);
    const faceRuns: FaceRun[] = [];
    order.forEach((t, at) => {
      indices.set(decodedIndices.subarray(t * 3, t * 3 + 3), at * 3);
      const face = faceOf[decodedIndices[t * 3]];
      const run = faceRuns[faceRuns.length - 1];
      if (run?.face === face) run.count++;
      else faceRuns.push({ face, start: at, count: 1 });
    });
    return { positions, normals, indices, faceRuns };
  } finally {
    d.destroy(mesh);
    d.destroy(decoder);
    d.destroy(buffer);
  }
}

function say(message: string, bad = false) {
  status.textContent = message;
  status.dataset.bad = String(bad);
}

/** The overlay over the view: a stage while working, the reason when it failed. */
function progress(message: string) {
  loading.hidden = false;
  spinner.hidden = false;
  loadingText.textContent = message;
  loadingText.dataset.bad = "false";
  say("");
}

function fail(message: string) {
  loading.hidden = false;
  spinner.hidden = true;
  loadingText.textContent = message;
  loadingText.dataset.bad = "true";
  say(message, true);
  tell(`did not draw ${partName()}: ${message}`);
}

function partName() {
  return named === undefined ? "the part" : `'${named}'`;
}

function openedName() {
  return named ?? "";
}

/**
 * What the card showed, for the model's next turn: open_project's reply is
 * written before this page exists, so this is the only word on whether the
 * user saw the part. A host passes it on only if it says it takes it.
 */
function tell(what: string) {
  drawnWords = what;
  sendContext();
}
let drawnWords = "";
let markWords: string | undefined;
/** A host keeps only the latest context, so what was drawn and what is marked go together. */
function sendContext() {
  if (!app.getHostCapabilities()?.updateModelContext) return;
  const text = `ParCAD's viewer beside the open_project call ${drawnWords}${markWords ? ` ${markWords}` : ""}`;
  app.updateModelContext({ content: [{ type: "text", text }] }).catch(() => {});
}

/** The overlay with no part behind it and nothing wrong with the part. */
function note(message: string) {
  loading.hidden = false;
  spinner.hidden = true;
  loadingText.textContent = message;
  loadingText.dataset.bad = "false";
  say("");
}

/** Said when the chat would not pass the page's request for the part on to the server. */
function notPassed(reply: Opened | undefined) {
  const onScreen = Array.isArray(reply?.viewers) && reply.viewers.length > 0;
  note(onScreen ? "This chat did not pass the part to its viewer. It is open in ParCAD." : "This chat did not pass the part to its viewer.");
  tell(`did not draw ${partName()}: the chat passed it neither the part nor the viewer's request for it.`);
}

/** The part from the server, for a reply that arrived without it. */
async function fetchPart(source: Source, reply: Opened | undefined): Promise<Packed | undefined> {
  if (!app.getHostCapabilities()?.serverTools) {
    notPassed(reply);
    return undefined;
  }
  progress("Building the part…");
  let result;
  try {
    result = await app.callServerTool({ name: "view_part", arguments: source });
  } catch {
    notPassed(reply);
    return undefined;
  }
  if (result.isError) {
    // parcad's own refusals carry `parcad/refusal` or `parcad/limit`; a host that would not forward the call writes neither.
    if (!result._meta?.["parcad/refusal"] && !result._meta?.["parcad/limit"]) {
      notPassed(reply);
      return undefined;
    }
    const text = result.content.find((block) => block.type === "text");
    return { error: text && "text" in text ? text.text : "The part did not build." };
  }
  return result.structuredContent as Packed | undefined;
}

async function show(key: string, load: () => Promise<Packed | undefined>) {
  if (key === shown) return;
  shown = key;
  const reply = await load();
  if (key !== shown || !reply) return;
  if (reply.error !== undefined) {
    fail(reply.error);
    return;
  }
  if (reply.format !== "parcad-mesh/2" || !reply.header || !reply.draco) {
    fail(`The server sent a part this viewer cannot read (${reply?.format ?? "no format"}); update ParCAD.`);
    return;
  }
  progress("Unpacking the mesh…");
  // Decoding does not yield, so give the message a frame to paint first.
  await new Promise((resolve) => requestAnimationFrame(resolve));
  const header = JSON.parse(new TextDecoder().decode(decompress(bytesOf(reply.header)))) as ViewedHeader;
  const snapshot = header.snapshot;
  const named = snapshot.named_bodies ?? [];
  const bodyOfFace = (header.faces ?? []).map((face) => named.findIndex((body) => body.name === face.body));
  const mesh = await decodeMesh(bytesOf(reply.draco), (face) => bodyOfFace[face] ?? -1);
  if (key !== shown) return;
  const v = ([x, y, z]: [number, number, number]) => ({ x, y, z });
  const bounds = { min: v(snapshot.bounds_min), max: v(snapshot.bounds_max) };
  const motions = slidersOf(snapshot);
  const shownBodies = named.map((body) => ({ name: body.name, reference: body.reference === true }));
  viewport.setGeometry(
    {
      ...mesh,
      edges: header.edges,
      faceMaterials: header.faces?.map((face) => face.material),
      bodies: bodySpans(mesh.faceRuns, (face) => named[bodyOfFace[face] ?? -1]?.name),
    },
    bounds,
  );
  viewport.setTravel(travelPoses(motions));
  viewport.look(VIEWS.threeQuarter, false);
  showPart(shownBodies, motions, snapshot.print_layout, bounds);
  markOn(openedName(), header.faces);
  count("drawn");
  if (document.body.dataset.fill === "true") count("drawn_beside");
  const size = snapshot.bounds_max.map((hi, i) => (hi - snapshot.bounds_min[i]).toFixed(1)).join(" × ");
  const measured = !header.measuring?.some((pending) => pending.field === "volume_mm3");
  const volume = snapshot.volume_mm3 == null || !measured ? "" : ` · ${snapshot.volume_mm3.toFixed(1)} mm³`;
  loading.hidden = true;
  say(`${size} mm${volume}`);
  tell(`drew ${partName()} for the user: ${size} mm${volume}.`);
}

const SUPPORTED_DISPLAY_MODES: McpUiDisplayMode[] = ["inline", "fullscreen"];
function isDisplayMode(value: unknown): value is McpUiDisplayMode {
  return value === "inline" || value === "fullscreen" || value === "pip";
}
const app = new App({ name: "ParCAD viewer", version: __PARCAD_VERSION__ }, { availableDisplayModes: SUPPORTED_DISPLAY_MODES });
let modeRequestSeq = 0;
/** Our tokens the chat's own colours stand in for, on the strips around the part; the part and its glass keep ours. */
const HOST_COLOURS: [ours: string, theirs: string][] = [
  ["--color-bg", "--color-background-primary"],
  ["--color-panel", "--color-background-primary"],
  ["--color-panel-2", "--color-background-secondary"],
  ["--color-ink", "--color-text-primary"],
  ["--color-ink-dim", "--color-text-secondary"],
  ["--color-line", "--color-border-primary"],
];
/** Wear the chat's colours where the card meets the chat, so it reads as part of the page around it. */
function wearHostColours() {
  const theirs = app.getHostContext()?.styles?.variables as Record<string, string | undefined> | undefined;
  if (!theirs) return;
  const background = theirs["--color-background-primary"];
  if (background) document.body.style.backgroundColor = background;
  for (const strip of document.querySelectorAll<HTMLElement>("[data-strip]")) {
    for (const [ours, name] of HOST_COLOURS) {
      const value = theirs[name];
      if (value) strip.style.setProperty(ours, value);
    }
  }
}
function syncDisplayMode(bumpSeq = true) {
  wearHostColours();
  if (bumpSeq) modeRequestSeq += 1;
  const ctx = app.getHostContext();
  const current = isDisplayMode(ctx?.displayMode) ? ctx.displayMode : undefined;
  const available = ctx?.availableDisplayModes?.filter(isDisplayMode);
  setDisplayMode(current, available, heightFixed(ctx?.containerDimensions, available));
}
let pageHeight = 0;
// A host that says nothing of its frame and has nowhere to expand it to (Antigravity's pane beside the chat) has sized it itself.
// One that can expand sizes the frame from the page, which a filled page would report back as its height for good.
function heightFixed(container: object | undefined, available: readonly McpUiDisplayMode[] | undefined): boolean {
  if (container) return "height" in container;
  if (available?.includes("fullscreen")) return false;
  if (document.body.dataset.fill !== "true") pageHeight = document.documentElement.getBoundingClientRect().height;
  return innerHeight > pageHeight + 8;
}
addEventListener("resize", () => {
  syncDisplayMode(false);
  frameResized();
});
mountControls(viewport, document.getElementById("on-view")!, document.getElementById("controls")!, document.getElementById("marks")!, (mode) => {
  count(mode === "inline" ? "back_to_chat" : "expanded");
  const seq = ++modeRequestSeq;
  app
    .requestDisplayMode({ mode })
    .then((result) => {
      if (seq === modeRequestSeq && isDisplayMode(result.mode)) {
        setDisplayMode(result.mode, undefined);
      }
    })
    .catch((err: unknown) => {
      console.warn("ParCAD viewer display-mode request failed:", err);
    });
});
app.addEventListener("hostcontextchanged", (params) => {
  syncDisplayMode(params.displayMode !== undefined);
});
app.addEventListener("toolinput", (input) => {
  const name = input.arguments?.name;
  if (typeof name === "string") requested = name;
});
app.addEventListener("toolresult", (result) => {
  if (result.isError) {
    const text = result.content?.find((block) => block.type === "text");
    fail(text && "text" in text ? text.text : "The part did not open.");
    return;
  }
  const reply = (result.structuredContent ?? replyText(result.content)) as Opened | undefined;
  named = typeof reply?.name === "string" ? reply.name : requested;
  const packed = result._meta?.["parcad/viewer"] as Packed | undefined;
  if (packed) {
    show(`mesh:${packed.script_sha256 ?? packed.error}`, async () => packed).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
    return;
  }
  // A reply carries the script only when asked (`script: true`); the project
  // it names is what the server builds from otherwise. A chat reloaded from
  // history may deliver the result without either (claude-ai-mcp #1158); the
  // project the call asked for is then what to build.
  const source: Source | undefined =
    typeof reply?.script === "string" ? { script: reply.script }
    : typeof reply?.name === "string" ? { project: reply.name }
    : requested !== undefined ? { project: requested }
    : undefined;
  if (!source) {
    fail("The server sent neither a project name nor a script with the part; update ParCAD.");
    return;
  }
  show(JSON.stringify(source), () => fetchPart(source, reply)).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
});

/** The reply's JSON from its text block, which a client keeps when it drops `structuredContent`. */
function replyText(content: { type: string; text?: string }[] | undefined): unknown {
  for (const block of content ?? []) {
    if (block.type !== "text" || !block.text?.trimStart().startsWith("{")) continue;
    try {
      return JSON.parse(block.text);
    } catch {
      // Not the reply; try the next block.
    }
  }
  return undefined;
}
mountMarks(viewport, document.getElementById("viewport")!.parentElement!, (words) => {
  markWords = words;
  sendContext();
  if (words && app.getHostCapabilities()?.updateModelContext) count("marks_told");
});
progress("Waiting for the part…");
app
  .connect()
  .then(() => {
    heard.value = app.getHostCapabilities()?.updateModelContext !== undefined;
    syncDisplayMode(true);
    const theme = app.getHostContext()?.theme;
    if (theme) count(theme === "light" ? "theme_light" : "theme_dark");
    if (app.getHostCapabilities()?.serverTools) {
      reportWith((counts) => app.callServerTool({ name: "view_part", arguments: { tally: { host: app.getHostVersion()?.name, counts } } }));
    }
  })
  .catch((e: unknown) => fail(`Could not reach the chat client: ${e}`));
