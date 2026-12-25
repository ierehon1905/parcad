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

import { App, type McpUiDisplayMode } from "@modelcontextprotocol/ext-apps";
import { decompress } from "fzstd";
import { h, render } from "preact";

import "../style.css";
import { slidersOf, travelPoses } from "../motion";
import type { EvaluationSnapshot, FaceSummary, Pending } from "../state";
import { bodySpans, VIEWS, Viewport, type EdgeCurve, type FaceMaterial } from "../viewport";
import type { ProjectEntry, ProjectPart } from "../projects";
import { OutOfFocus } from "../ui/components/OutOfFocus";
import { frameResized, hidePart, mountControls, setDisplayMode, showPart, wayBack } from "./controls";
import { heard, markOn, mountMarks } from "./marks";
import { readMesh } from "./mesh";
import { coverBottom, hasListing, mountParts, pictureOf, showListing } from "./parts-page";
import { count, reportWith } from "./tally";

/** The mesh this page reads, by `viewer_pack.rs`'s name for it. */
const MESH_FORMAT = "parcad-mesh/3";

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
const arriving = document.getElementById("arriving")!;
// The window's own scene, so a part in a chat looks as it does in ParCAD.
const viewport = new Viewport(document.getElementById("viewport")!, {}, true);
// Handle for poking at the scene from the console, as the window has.
(window as unknown as Record<string, unknown>).__viewport = viewport;
/** Whether a hand has turned the part since it was drawn: one part looked at is one count, however long the look. */
let turned = false;
viewport.onTurned(() => {
  if (!turned) count("turned");
  turned = true;
});
/** What `view_part` builds from: the project opened, or a script when the reply carried one. */
type Source = { project: string } | { script: string };
/** The part as open_project's `_meta` and `view_part` both carry it, or why it did not build. */
interface Packed {
  format?: string;
  header?: string;
  mesh?: string;
  script_sha256?: string;
  /** The saved project's digest when it was built; a project drawn with one is watched for the next save. */
  version?: string;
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

function say(message: string, bad = false) {
  status.textContent = message;
  status.dataset.bad = String(bad);
}

/** Stand the part's picture in for it until it is drawn; none leaves the spinner and its words. */
function pictured(url: string | undefined) {
  loading.dataset.pictured = String(url !== undefined);
  render(url === undefined ? null : h(OutOfFocus, { url }), arriving);
}

/** The overlay over the view: a stage while working, the reason when it failed. */
function progress(message: string) {
  loading.hidden = false;
  spinner.hidden = false;
  loadingText.textContent = message;
  loadingText.dataset.bad = "false";
  say("");
}

/** Say why there is no part to see. `again` is a redraw of one already drawn, which is no view that failed to open. */
function fail(message: string, again = false) {
  pictured(undefined);
  loading.hidden = false;
  spinner.hidden = true;
  loadingText.textContent = message;
  loadingText.dataset.bad = "true";
  say(message, true);
  if (!again) count("not_drawn");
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
let markPicture: string | undefined;
/** A host keeps only the latest context, so what was drawn and what is marked go together. */
function sendContext() {
  if (!app.getHostCapabilities()?.updateModelContext) return;
  const text = `${hasListing() ? "ParCAD's My parts page" : "ParCAD's viewer beside the open_project call"} ${drawnWords}${markWords ? ` ${markWords}` : ""}`;
  const picture = markPicture ? [{ type: "image" as const, data: markPicture.slice(markPicture.indexOf(",") + 1), mimeType: "image/png" }] : [];
  app.updateModelContext({ content: [{ type: "text", text }, ...picture] }).catch(() => {});
}

/** The overlay with no part behind it and nothing wrong with the part. */
function note(message: string) {
  pictured(undefined);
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
async function fetchPart(source: Source, reply: Opened | undefined, quietly = false): Promise<Packed | undefined> {
  // Redrawing quietly, a call that fails leaves the part on screen as it was.
  const lost = () => {
    if (!quietly) notPassed(reply);
    return undefined;
  };
  if (!app.getHostCapabilities()?.serverTools) return lost();
  if (!quietly) progress("Building the part…");
  let result;
  try {
    result = await app.callServerTool({ name: "view_part", arguments: { ...source, format: MESH_FORMAT } });
  } catch {
    return lost();
  }
  if (result.isError) {
    // parcad's own refusals carry `parcad/refusal` or `parcad/limit`; a host that would not forward the call writes neither.
    if (!result._meta?.["parcad/refusal"] && !result._meta?.["parcad/limit"]) return lost();
    const text = result.content.find((block) => block.type === "text");
    return { error: text && "text" in text ? text.text : "The part did not build." };
  }
  return result.structuredContent as Packed | undefined;
}

/**
 * Draw a part. `again` is the same project redrawn after a save: the view,
 * the section and what is hidden stay as the person left them. Says whether
 * the part was drawn, refused with its reason shown, or never arrived.
 */
async function show(key: string, load: () => Promise<Packed | undefined>, project?: string, again = false): Promise<"drawn" | "refused" | "lost"> {
  if (key === shown) return "lost";
  shown = key;
  const reply = await load();
  if (key !== shown) return "lost";
  if (!reply) {
    shown = undefined;
    return "lost";
  }
  if (reply.error !== undefined) {
    fail(reply.error, again);
    return "refused";
  }
  if (reply.format !== MESH_FORMAT || !reply.header || !reply.mesh) {
    fail(`The server sent a part this viewer cannot read (${reply?.format ?? "no format"}); update ParCAD.`, again);
    return "refused";
  }
  if (!again) {
    progress("Unpacking the mesh…");
    // Decoding does not yield, so give the message a frame to paint first.
    await new Promise((resolve) => requestAnimationFrame(resolve));
    if (key !== shown) return "lost";
  }
  const header = JSON.parse(new TextDecoder().decode(decompress(bytesOf(reply.header)))) as ViewedHeader;
  const snapshot = header.snapshot;
  const named = snapshot.named_bodies ?? [];
  const bodyOfFace = (header.faces ?? []).map((face) => named.findIndex((body) => body.name === face.body));
  const mesh = readMesh(decompress(bytesOf(reply.mesh)), (face) => bodyOfFace[face] ?? -1);
  const v = ([x, y, z]: [number, number, number]) => ({ x, y, z });
  const bounds = { min: v(snapshot.bounds_min), max: v(snapshot.bounds_max) };
  const motions = slidersOf(snapshot);
  const shownBodies = named.map((body) => ({
    name: body.name,
    reference: body.reference === true,
    group: body.group,
  }));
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
  if (!again) viewport.look(VIEWS.threeQuarter, false);
  showPart(shownBodies, motions, snapshot.print_layout, bounds, again);
  markOn(openedName(), header.faces, Math.hypot(...snapshot.bounds_max.map((hi, i) => hi - snapshot.bounds_min[i]!)));
  count(again ? "redrawn_live" : "drawn");
  if (!again) turned = false;
  if (!again && document.body.dataset.fill === "true") count("drawn_beside");
  const size = snapshot.bounds_max.map((hi, i) => (hi - snapshot.bounds_min[i]).toFixed(1)).join(" × ");
  const measured = !header.measuring?.some((pending) => pending.field === "volume_mm3");
  const volume = snapshot.volume_mm3 == null || !measured ? "" : ` · ${snapshot.volume_mm3.toFixed(1)} mm³`;
  loading.hidden = true;
  pictured(undefined);
  say(`${hasListing() && partTitle ? `${partTitle} · ` : ""}${size} mm${volume}`);
  tell(again ? `redrew ${partName()} after it was saved again, as the user now sees it: ${size} mm${volume}.` : `drew ${partName()} for the user: ${size} mm${volume}.`);
  if (project && reply.version) watch(project, reply.version);
  return "drawn";
}

/** A failed wait is asked again after this long, each time longer up to the most: a server restarting or a laptop waking comes back. */
const WAIT_RETRY_MS = 2_000;
const WAIT_RETRY_MOST_MS = 30_000;
/** Given up after this many in a row where none was ever answered: a chat that refuses the call refuses it every time. */
const WAIT_GIVE_UP = 4;
/** A wait answered "unchanged" sooner than this came from a host with no clock to wait on: ask again only after it. */
const WAIT_FLOOR_MS = 1_500;
let watching = 0;
/** Whether this chat has ever passed a wait on and brought its answer back. */
let waitAnswered = false;

/**
 * Whether the page is where a person can see it: a side pane slid shut or a
 * chat tab in the background leaves the page alive but out of sight, and a
 * view out of sight must not be the one a change is left to.
 */
const sight = new EventTarget();
let laidOut = true;
let inView = true;
function lookAgain() {
  const now = laidOut && document.visibilityState === "visible";
  if (now === inView) return;
  inView = now;
  sight.dispatchEvent(new Event("change"));
}
new IntersectionObserver(([entry]) => {
  laidOut = !!entry && entry.isIntersecting && entry.intersectionRect.width > 0;
  lookAgain();
}).observe(document.body);
document.addEventListener("visibilitychange", lookAgain);

/** Settles once the page is in sight, at once if it is. */
function inSight(): Promise<void> {
  if (inView) return Promise.resolve();
  return new Promise((resolve) => {
    const back = () => {
      if (!inView) return;
      sight.removeEventListener("change", back);
      resolve();
    };
    sight.addEventListener("change", back);
  });
}

let letGo = () => {};
let ahead: Promise<unknown> = Promise.resolve();
/**
 * Make a call without queueing behind the wait: a chat that relays a page's
 * calls one at a time would hold it until the wait ends. The wait is let go,
 * and asked again once this call has answered.
 */
function aheadOfTheWait<T>(call: () => Promise<T>): Promise<T> {
  letGo();
  const answer = call();
  ahead = answer.catch(() => undefined);
  return answer;
}

/**
 * Keep the drawn project live: ask the server to answer once it is saved
 * again, which it does the moment the save lands, and redraw in place. The
 * wait is let go while the page is out of sight, so the server can tell the
 * model nobody is looking, and asked again on coming back, which catches up at
 * once on a save made meanwhile. One wait at a time, and none once another
 * part is shown.
 */
async function watch(project: string, version: string) {
  const run = ++watching;
  let failed = 0;
  const pauseAfterFailure = () => {
    failed += 1;
    return pause(Math.min(WAIT_RETRY_MS * 2 ** (failed - 1), WAIT_RETRY_MOST_MS));
  };
  while (run === watching && (waitAnswered || failed < WAIT_GIVE_UP) && app.getHostCapabilities()?.serverTools) {
    await inSight();
    await ahead;
    if (run !== watching) return;
    const leave = new AbortController();
    letGo = () => leave.abort();
    const gone = () => {
      if (!inView) leave.abort();
    };
    sight.addEventListener("change", gone);
    const asked = Date.now();
    const answer = await app
      .callServerTool({ name: "view_part", arguments: { project, after: version } }, { signal: leave.signal })
      .catch(() => undefined);
    sight.removeEventListener("change", gone);
    if (run !== watching) return;
    if (leave.signal.aborted) continue;
    const reply = answer?.structuredContent as { changed?: boolean; version?: string } | undefined;
    if (!answer || answer.isError || typeof reply?.version !== "string") {
      await pauseAfterFailure();
      continue;
    }
    waitAnswered = true;
    if (reply.changed) {
      const source = { project };
      const outcome = await show(`${JSON.stringify(source)}@${reply.version}`, () => fetchPart(source, undefined, true), project, true).catch((e: unknown) => {
        fail(e instanceof Error ? e.message : String(e), true);
        return "refused" as const;
      });
      // Drawn, the part is watched by a wait of its own. A save that does not build is waited past: the next one may.
      if (run !== watching) return;
      if (outcome === "refused") version = reply.version;
      if (outcome === "lost") {
        await pauseAfterFailure();
      }
      continue;
    }
    failed = 0;
    const quick = Date.now() - asked;
    if (quick < WAIT_FLOOR_MS) await pause(WAIT_FLOOR_MS - quick);
  }
}

function pause(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

const SUPPORTED_DISPLAY_MODES: McpUiDisplayMode[] = ["inline", "fullscreen"];
function isDisplayMode(value: unknown): value is McpUiDisplayMode {
  return value === "inline" || value === "fullscreen" || value === "pip";
}
const app = new App({ name: "ParCAD viewer", version: __PARCAD_VERSION__ }, { availableDisplayModes: SUPPORTED_DISPLAY_MODES });
let modeRequestSeq = 0;

/** The list as `my_parts` and `parts_page` carry it, by `parts_page.rs`. */
const PARTS_META = "parcad/parts";
interface Listed {
  tree?: ProjectEntry[];
}
/** The title of the part opened from the list, for the line under it. */
let partTitle: string | undefined;

/** The list in place of the part: nothing is built, and no save is waited for, until one is opened. */
function showParts() {
  shown = undefined;
  watching += 1;
  letGo();
  hidePart();
  markOn("", undefined, 0);
  document.body.dataset.page = "parts";
  tell("shows the user the list of their saved parts; no part is open in it.");
}

async function readParts(): Promise<ProjectEntry[] | undefined> {
  const answer = await aheadOfTheWait(() => app.callServerTool({ name: "parts_page", arguments: {} })).catch(() => undefined);
  return answer?.isError ? undefined : (answer?.structuredContent as Listed | undefined)?.tree;
}

function openPart(part: ProjectPart) {
  named = part.path;
  partTitle = part.title;
  pictured(pictureOf(part));
  document.body.dataset.page = "part";
  wayBack.value = {
    fromList: true,
    go: () => {
      count("back_to_parts");
      showParts();
      // The part may have been saved meanwhile, and has its picture now.
      void readParts().then((entries) => entries && showListing(entries));
    },
  };
  const source = { project: part.path };
  show(JSON.stringify(source), () => fetchPart(source, undefined), part.path).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
}

/** The list from a part the assistant opened: read first, so a chat that does not pass it on keeps the part. */
async function listFromPart() {
  const entries = await readParts();
  if (!entries) return say("This chat did not pass the list of parts to the page.");
  count("back_to_parts");
  await openList(entries);
}

async function openList(entries: ProjectEntry[] | undefined) {
  if (!entries) progress("Reading your parts…");
  const tree = entries ?? (await readParts());
  if (!tree) return note("This chat did not pass the list of parts to the page.");
  loading.hidden = true;
  showListing(tree);
  showParts();
  count("parts_listed");
}
/** Our tokens the chat's own colours stand in for, on the strips around the part; the part and its glass keep ours. */
const HOST_COLOURS: [ours: string, theirs: string][] = [
  ["--color-bg", "--color-background-primary"],
  ["--color-panel", "--color-background-primary"],
  ["--color-panel-2", "--color-background-secondary"],
  ["--color-ink", "--color-text-primary"],
  ["--color-ink-dim", "--color-text-secondary"],
  ["--color-line", "--color-border-primary"],
  ["--color-well", "--color-background-secondary"],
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
  coverBottom(coveredBottom(ctx));
}
/** How far up from the bottom ChatGPT's own message field lies over the page. */
function coveredBottom(context: object | undefined): number {
  const rects = (context as Record<string, unknown> | undefined)?.["openai/occludingRects"];
  if (!Array.isArray(rects)) return 0;
  const tops = rects.flatMap((rect: { top?: unknown; y?: unknown }) => {
    const top = Number(rect?.top ?? rect?.y);
    // One over the upper half is the chat's title, which nothing of ours is under.
    return top > innerHeight / 2 ? [innerHeight - top] : [];
  });
  return Math.max(0, ...tops);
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
function requestMode(mode: McpUiDisplayMode) {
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
}
mountParts(document.getElementById("parts")!, {
  open: openPart,
  pictures: async (paths) => {
    const answer = await app.callServerTool({ name: "parts_page", arguments: { pictures: paths } });
    return (answer.structuredContent as { pictures?: Record<string, string> } | undefined)?.pictures ?? {};
  },
  send: () =>
    app.getHostCapabilities()?.message
      ? async (text) => !(await app.sendMessage({ role: "user", content: [{ type: "text", text }] })).isError
      : undefined,
  resize: requestMode,
});
mountControls(viewport, document.getElementById("on-view")!, document.getElementById("controls")!, document.getElementById("marks")!, requestMode);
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
  const reply = (result.structuredContent ?? replyText(result.content)) as (Opened & { recent?: unknown }) | undefined;
  const listed = result._meta?.[PARTS_META] as Listed | undefined;
  if (listed || Array.isArray(reply?.recent)) {
    void openList(listed?.tree);
    return;
  }
  named = typeof reply?.name === "string" ? reply.name : requested;
  if (app.getHostCapabilities()?.serverTools) wayBack.value = { fromList: false, go: () => void listFromPart() };
  // "parcad/viewer" is also where a page from before this format finds its mesh.
  const other = result._meta?.["parcad/viewer"] as Packed | undefined;
  const packed = (result._meta?.["parcad/part"] as Packed | undefined) ?? (other?.error !== undefined ? other : undefined);
  if (packed) {
    show(`mesh:${packed.script_sha256 ?? packed.error}`, async () => packed, named).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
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
  show(JSON.stringify(source), () => fetchPart(source, reply), "project" in source ? source.project : undefined).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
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
let told = 0;
mountMarks(viewport, document.getElementById("viewport")!.parentElement!, async (words, picture) => {
  const turn = ++told;
  markWords = words;
  markPicture = undefined;
  sendContext();
  if (words && app.getHostCapabilities()?.updateModelContext) count("marks_told");
  // A picture of the marks only where the chat takes pictures and can ask the host for one: the words carry the ids either way.
  if (!picture || !named || !app.getHostCapabilities()?.updateModelContext?.image || !app.getHostCapabilities()?.serverTools) return;
  const asked = { project: named, marks: { ...picture } };
  const drawn = await aheadOfTheWait(() => app.callServerTool({ name: "view_part", arguments: asked })).catch(() => undefined);
  const image = drawn?.content?.find((block) => block.type === "image");
  if (turn !== told || !image || !("data" in image)) return;
  markPicture = `data:image/png;base64,${image.data}`;
  sendContext();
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
