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
import { effect, signal } from "@preact/signals";
import { h, render } from "preact";

import "../style.css";
import { slidersOf, travelPoses } from "../motion";
import { VIEWS, Viewport } from "../viewport";
import type { ProjectEntry, ProjectPart } from "../projects";
import { OutOfFocus } from "../ui/components/OutOfFocus";
import { EN, measured, said, words as spoken, type Said, type Words } from "../words";
import { startClock, stopClock } from "./build-clock";
import type { Drawn } from "./card-drawing";
import { filled, frameResized, hidePart, mountControls, narrow, type PhotoWaits, reframeSoon, setDisplayMode, showPart, toList, viewPicked } from "./controls";
import { heard, markCount, markOn, mountMarks } from "./marks";
import { MESH_FORMAT, unpacked } from "./packed";
import { drawing, hasListing, mountParts, pictureOf, showListing } from "./parts-page";
import type { DressOffer } from "../ui/photo-dress";
import { card, follow, PHOTO_FORMAT, type Dress, type Following, type PackedPhoto, type Photographer } from "../photo-tracer";
import { Refused, whole } from "./pieces";
import { lastTold, serverSays, shareThrough, sharePart, type Told } from "./share";
import { ofThisPage } from "./sight";
import { askThrough, guest } from "./sign-in";
import { askedFor, wordsOf } from "./speaking";
import { pause, Wait, type Waited } from "./wait";
import { count, reportWith } from "./tally";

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
  lines?: string;
  script_sha256?: string;
  /** The saved project's digest when it was built; a project drawn with one is watched for the next save. */
  version?: string;
  /** Said of a part drawn at a glance: whether `view_part` has the finer mesh. */
  finer?: boolean;
  error?: Said;
}
/** open_project's reply, as much of it as this page reads. */
interface Opened {
  name?: unknown;
  script?: unknown;
  viewers?: unknown;
}
let shown: string | undefined;
/** The version of the part on screen, or its script's digest where nothing saved it: the same for its light and its whole mesh. */
let drawnAs: string | undefined;
/** What the part on screen was built from, for a photo of it. */
let drawnFrom: Source | undefined;
/** The longest any build of the part on screen took: what one from nothing may take again. */
let longestBuildMs: number | undefined;
/** The project `open_project` was called with, for a result that arrives without its structured half. */
let requested: string | undefined;
/** Why the part did not come with the reply, in the server's words. */
let apart: string | undefined;
/** The part this card is for, as the reply or the call named it. */
let named: string | undefined;

/** What the line under the part and the overlay say, kept as what was meant: the chat may name its language after the first of it. */
const line = signal<Said>("");
const overlay = signal<Said>("");
effect(() => void (status.textContent = said(line.value, spoken.value)));
effect(() => void (loadingText.textContent = said(overlay.value, spoken.value)));

function say(message: Said, bad = false) {
  line.value = message;
  status.dataset.bad = String(bad);
}

/** Stand the part's picture in for it until it is drawn; none leaves the spinner and its words. */
function pictured(url: string | undefined) {
  loading.dataset.pictured = String(url !== undefined);
  render(url === undefined ? null : h(OutOfFocus, { url }), arriving);
}

/** The overlay over the view: a stage while working, the reason when it failed. */
function progress(message: Said) {
  loading.hidden = false;
  spinner.hidden = false;
  overlay.value = message;
  loadingText.dataset.bad = "false";
  say("");
}

/** Say why there is no part to see. `again` is a redraw of one already drawn, which is no view that failed to open. */
function fail(message: Said, again = false) {
  pictured(undefined);
  loading.hidden = false;
  spinner.hidden = true;
  overlay.value = message;
  loadingText.dataset.bad = "true";
  say(message, true);
  if (!again) count("not_drawn");
  tell(`did not draw ${partName()}: ${said(message, EN)}`);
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
function note(message: Said) {
  pictured(undefined);
  loading.hidden = false;
  spinner.hidden = true;
  overlay.value = message;
  loadingText.dataset.bad = "false";
  say("");
}

/** Said when the chat would not pass the page's request for the part on to the server. */
function notPassed(reply: Opened | undefined) {
  const onScreen = Array.isArray(reply?.viewers) && reply.viewers.length > 0;
  const why = apart ? `${sentence(apart)} ` : "";
  note(({ notPassed, openInApp }) => `${why}${notPassed}${onScreen ? ` ${openInApp}` : ""}`);
  tell(`did not draw ${partName()}: ${apart ? `${apart}, and ` : ""}the chat passed it neither the part nor the viewer's request for it.`);
}

const sentence = (words: string) => `${words[0]!.toUpperCase()}${words.slice(1)}.`;

/** The most a part's build is waited for: past the server's own limit, so that its reason arrives and not the SDK's minute. */
const BUILD_WAIT_MS = 180_000;

/** The part from the server, for a reply that arrived without it. */
async function fetchPart(source: Source, reply: Opened | undefined, quietly = false): Promise<Packed | undefined> {
  const asked = shown;
  let arrived = () => {};
  // Redrawing quietly, a call that fails leaves the part on screen as it was.
  const lost = () => {
    if (!quietly) notPassed(reply);
    return undefined;
  };
  if (!app.getHostCapabilities()?.serverTools) return lost();
  if (!quietly) {
    progress(({ building }) => building);
    arrived = startClock((seconds) => {
      if (shown !== asked) return;
      const waited: Said = ({ buildingFor }) => buildingFor(seconds);
      // Under the picture where there is one: nothing is said over it.
      if (loading.dataset.pictured === "true") say(waited);
      else overlay.value = waited;
    });
    tell(`is still building ${partName()}, and shows no part yet.`);
  }
  let result;
  try {
    result = await app.callServerTool({ name: "view_part", arguments: { ...source, format: MESH_FORMAT } }, { timeout: BUILD_WAIT_MS });
  } catch {
    return lost();
  } finally {
    arrived();
  }
  if (result.isError) {
    // parcad's own refusals carry `parcad/refusal` or `parcad/limit`; a host that would not forward the call writes neither.
    if (!result._meta?.["parcad/refusal"] && !result._meta?.["parcad/limit"]) return lost();
    const text = result.content.find((block) => block.type === "text");
    return { error: text && "text" in text ? text.text : ({ notBuilt }) => notBuilt };
  }
  // Some chats answer the call and leave its content out.
  return (result.structuredContent as Packed | undefined) ?? lost();
}

/** Why a part is drawn: opened; the same project after a save; or the finer mesh of one shown at a glance. */
type Why = "opened" | "saved" | "finer";

/**
 * Draw a part. After a save, or with its finer mesh, the view, the section
 * and what is hidden stay as the person left them. Says whether the part was
 * drawn, refused with its reason shown, or never arrived.
 */
async function show(key: string, load: () => Promise<Packed | undefined>, project?: string, why: Why = "opened"): Promise<"drawn" | "refused" | "lost"> {
  if (key === shown) return "lost";
  const again = why !== "opened";
  const before = shown;
  shown = key;
  const reply = await load();
  if (key !== shown) return "lost";
  // A finer mesh that does not come leaves the light one, which is the same part.
  if (why === "finer" && (!reply || reply.error !== undefined)) {
    shown = before;
    return "lost";
  }
  if (!reply) {
    shown = undefined;
    return "lost";
  }
  if (reply.error !== undefined) {
    fail(reply.error, again);
    return "refused";
  }
  if (reply.format !== MESH_FORMAT || !reply.header || !reply.mesh || !reply.lines) {
    fail(({ unreadable }) => unreadable(reply.format ?? "no format"), again);
    return "refused";
  }
  if (!again) {
    progress(({ unpacking }) => unpacking);
    // Decoding does not yield, so give the message a frame to paint first.
    await new Promise((resolve) => requestAnimationFrame(resolve));
    if (key !== shown) return "lost";
  }
  const { header, geometry, bounds } = unpacked({ header: reply.header, mesh: reply.mesh, lines: reply.lines });
  const snapshot = header.snapshot;
  longestBuildMs = Math.max(again ? (longestBuildMs ?? 0) : 0, snapshot.kernel_ms ?? 0);
  const named = snapshot.named_bodies ?? [];
  const motions = slidersOf(snapshot, header.motions);
  const shownBodies = named.map((body) => ({
    name: body.name,
    reference: body.reference === true,
    group: body.group,
  }));
  viewport.setGeometry(geometry, bounds);
  viewport.setTravel(travelPoses(motions));
  if (!again) viewport.look(VIEWS.threeQuarter, false);
  showPart(openedName(), shownBodies, motions, snapshot.print_layout, bounds, again);
  const same = drawnAs;
  drawnAs = reply.version ?? reply.script_sha256;
  // The finer mesh has the same faces under the same numbers: what was marked on the light one stands.
  if (why !== "finer" || drawnAs !== same) markOn(openedName(), header.faces, Math.hypot(...snapshot.bounds_max.map((hi, i) => hi - snapshot.bounds_min[i]!)));
  if (why !== "finer") {
    count(again ? "redrawn_live" : "drawn");
    // The project it was drawn from, and none for a script: only a saved part has a link.
    sharePart(drawnFrom && "project" in drawnFrom ? drawnFrom.project : undefined);
  }
  if (!again) turned = false;
  if (!again && document.body.dataset.fill === "true") count("drawn_beside");
  const unmeasured = header.measuring?.some((pending) => pending.field === "volume_mm3");
  const volume = unmeasured ? undefined : snapshot.volume_mm3;
  const sizes = (language: Words, whole = true) => {
    const size = snapshot.bounds_max.map((hi, i) => measured(hi - snapshot.bounds_min[i]!, 1, language)).join(" × ");
    return `${size} ${language.mm}${volume == null || !whole ? "" : ` · ${measured(volume, 1, language)} ${language.mm3}`}`;
  };
  loading.hidden = true;
  pictured(undefined);
  const finer = reply.finer === true && drawnFrom !== undefined && app.getHostCapabilities()?.serverTools !== undefined;
  const title = hasListing() && partTitle ? `${partTitle} · ` : "";
  // Without the volume where room is short: on a phone, and in the corner of a filled frame.
  const words = (language: Words) => `${title}${sizes(language, !narrow.value && !filled.value)}`;
  say((language) => {
    if (reply.finer === undefined) return words(language);
    return `${words(language)} · ${finer ? language.addingDetail : language.simplified}`;
  });
  tell(why === "saved" ? `redrew ${partName()} after it was saved again, as the user now sees it: ${sizes(EN)}.` : `drew ${partName()} for the user: ${sizes(EN)}.`);
  if (finer) void sharpen(drawnFrom!, key, project, reply, words);
  else if (project && reply.version) void wait.on(project, reply.version);
  return "drawn";
}

/** The whole mesh of a part shown at a glance, swapped in under the same view; then the part is watched. */
async function sharpen(source: Source, key: string, project: string | undefined, light: Packed, words: (language: Words) => string) {
  const sharper = `${key}+finer`;
  const outcome = await show(sharper, () => fetchPart(source, undefined, true), project, "finer").catch(() => {
    if (shown === sharper) shown = key;
    return "lost" as const;
  });
  if (outcome === "drawn" || shown !== key) return;
  say((language) => `${words(language)} · ${language.simplified}`);
  if (project && light.version) void wait.on(project, light.version);
}

const sight = ofThisPage();
const wait = new Wait(sight, {
  async ask(project, version, signal) {
    if (!app.getHostCapabilities()?.serverTools) return undefined;
    const answer = await app.callServerTool({ name: "watch_part", arguments: { project, after: version, known: lastTold() } }, { signal }).catch(() => undefined);
    const reply = answer?.structuredContent as Partial<Waited> | undefined;
    const whole = !answer?.isError && typeof reply?.changed === "boolean" && typeof reply.version === "string";
    return whole ? (reply as Waited) : undefined;
  },
  heard: serverSays,
  redraw(project, version) {
    const source = { project };
    return show(`${JSON.stringify(source)}@${version}`, () => fetchPart(source, undefined, true), project, "saved").catch((e: unknown) => {
      fail(e instanceof Error ? e.message : String(e), true);
      return "refused" as const;
    });
  },
});

/** The scenes this page has, newest last: one photographed again after a look at the model is not fetched again. */
const photos = new Map<string, Promise<PackedPhoto>>();
const PHOTOS_KEPT = 3;

/** A piece is made already and only has to be brought: one not here by then was lost. */
const PIECE_WAIT_MS = 30_000;

function photoOf(source: Source, dress: Dress, says: (share: number) => void): Promise<PackedPhoto> {
  const key = `${drawnAs}|${JSON.stringify(dress)}`;
  const kept = photos.get(key);
  if (kept) return kept;
  const send = async (what: Record<string, unknown>, timeout: number) => {
    const result = await app.callServerTool({ name: "view_part", arguments: { ...source, format: PHOTO_FORMAT, ...what } }, { timeout });
    const text = result.content.find((block) => block.type === "text");
    if (!result.isError) return result.structuredContent;
    const said = text && "text" in text ? text.text : "the server gave no reason.";
    throw result._meta?.["parcad/refusal"] || result._meta?.["parcad/limit"] ? new Refused(said) : new Error(said);
  };
  const asked = wait.ahead(() =>
    whole({
      async first() {
        const photo = (await send({ photo: dress }, BUILD_WAIT_MS)) as PackedPhoto | undefined;
        if (photo?.format !== PHOTO_FORMAT) throw new Refused("this ParCAD takes no photo in a chat; update it.");
        return photo;
      },
      async piece(of, at) {
        const sent = (await send({ piece: { of, at } }, PIECE_WAIT_MS)) as { piece?: string } | undefined;
        if (sent?.piece === undefined) throw new Error("the chat brought an empty answer.");
        return sent.piece;
      },
      inSight: () => sight.inSight(),
      pause,
      says,
    }),
  );
  photos.set(key, asked);
  asked.catch(() => photos.delete(key));
  if (photos.size > PHOTOS_KEPT) photos.delete(photos.keys().next().value!);
  return asked;
}

function photograph(canvas: HTMLCanvasElement, says: (what: Said | PhotoWaits | undefined) => void, offers: (what: DressOffer) => void): Photographer {
  let asked = 0;
  let following: Following | undefined;
  async function take(dress: Dress) {
    const mine = ++asked;
    says({ photo: mine, buildMs: longestBuildMs });
    try {
      const gpu = await card();
      if (!gpu) throw new Error("this page has no graphics card to draw on.");
      if (!drawnFrom) throw new Error("there is no part yet.");
      const photo = await photoOf(drawnFrom, dress, (share) => {
        if (mine === asked && share < 1) says(({ photoLoading }) => photoLoading(Math.round(100 * share)));
      });
      if (mine !== asked) return;
      offers(photo.offers);
      // The photo before stays on screen until this one's first picture.
      if (following) following.wear(photo);
      else {
        following = follow(gpu, photo, viewport, canvas, {
          inSight: () => sight.inSight(),
          failed(why) {
            following = undefined;
            says(({ noPhoto }) => noPhoto(why));
          },
        });
      }
      says(undefined);
      (window as unknown as Record<string, unknown>).__photo = following;
    } catch (err) {
      if (mine === asked) says(({ noPhoto, photoAgain }) => `${noPhoto(err instanceof Error ? err.message : String(err))} ${photoAgain}`);
    }
  }
  return {
    take: (dress) => void take(dress),
    stop() {
      asked++;
      following?.stop();
    },
  };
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
  guest?: boolean;
}
/** The part the assistant opened. A person who has not signed in is found by it, so every call for the list names it. */
let ofTheChat: string | undefined;
/** How soon a guest's list is read again: the page has no wait while it shows the list. */
const LIST_AGAIN_MS = 15_000;
let listShown = 0;
/** The title of the part opened from the list, for the line under it. */
let partTitle: string | undefined;

/** The list in place of the part: nothing is built, and no save is waited for, until one is opened. */
function showParts() {
  shown = undefined;
  wait.stop();
  stopClock();
  drawing.resume();
  hidePart();
  markOn("", undefined, 0);
  document.body.dataset.page = "parts";
  tell("shows the user the list of their saved parts; no part is open in it.");
  void readUntilSignedIn();
}

async function readParts(): Promise<Listed | undefined> {
  const answer = await wait.ahead(() => app.callServerTool({ name: "parts_page", arguments: { link: ofTheChat, list: true } })).catch(() => undefined);
  return answer?.isError ? undefined : (answer?.structuredContent as Listed | undefined);
}

/** A guest who signs in meanwhile finds their own list in place of this one. */
async function readUntilSignedIn() {
  const run = ++listShown;
  while (guest.value) {
    await pause(LIST_AGAIN_MS);
    await sight.inSight();
    if (run !== listShown || document.body.dataset.page !== "parts") return;
    const now = await readParts();
    if (now?.tree && !now.guest) showListing(now.tree);
  }
}

function openPart(part: ProjectPart) {
  named = part.path;
  partTitle = part.title;
  drawing.hold();
  pictured(pictureOf(part));
  document.body.dataset.page = "part";
  toList.value = () => {
    count("back_to_parts");
    showParts();
    // The part may have been saved meanwhile, and has its picture now.
    void readParts().then((now) => now?.tree && showListing(now.tree, now.guest));
  };
  const source = { project: part.path };
  drawnFrom = source;
  show(JSON.stringify(source), () => fetchPart(source, undefined), part.path).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
}

/** The list from a part the assistant opened: read first, so a chat that does not pass it on keeps the part. */
async function listFromPart() {
  const listed = await readParts();
  if (!listed?.tree) return say(({ listNotPassed }) => listNotPassed);
  count("back_to_parts");
  await openList(listed);
}

async function openList(listed: Listed | undefined) {
  if (!listed?.tree) progress(({ readingParts }) => readingParts);
  const { tree, guest } = listed?.tree ? listed : ((await readParts()) ?? {});
  await speaking;
  if (!tree) return note(({ listNotPassed }) => listNotPassed);
  loading.hidden = true;
  showListing(tree, guest);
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
/** On glass over the part, where the chat's colours would be dark on dark. */
const overPart = (strip: HTMLElement) => document.body.dataset.fill === "true" && floor.contains(strip);
/** Wear the chat's colours where the card meets the chat, so it reads as part of the page around it. */
function wearHostColours() {
  const theirs = app.getHostContext()?.styles?.variables as Record<string, string | undefined> | undefined;
  if (!theirs) return;
  const background = theirs["--color-background-primary"];
  if (background) document.body.style.backgroundColor = background;
  for (const strip of document.querySelectorAll<HTMLElement>("[data-strip]")) {
    for (const [ours, name] of HOST_COLOURS) {
      const value = overPart(strip) ? undefined : theirs[name];
      if (value) strip.style.setProperty(ours, value);
      else strip.style.removeProperty(ours);
    }
  }
}
function syncDisplayMode(bumpSeq = true) {
  if (bumpSeq) modeRequestSeq += 1;
  const ctx = app.getHostContext();
  const current = isDisplayMode(ctx?.displayMode) ? ctx.displayMode : undefined;
  const available = ctx?.availableDisplayModes?.filter(isDisplayMode);
  setDisplayMode(current, available, heightFixed(ctx?.containerDimensions, available));
  covered = coveredBy(ctx);
  document.body.style.setProperty("--covered-bottom", `${covered.bottom}px`);
  settleFloor();
}
/** After any change of mode: a strip that floats now wears our colours, and the part is framed over what floats. */
function settleFloor() {
  wearHostColours();
  measureFloor();
}
const floor = document.getElementById("floor")!;
const marksLine = document.getElementById("marks")!;
/** What the chat lays over the foot of the page: how far up it comes, and how much is clear on each side of it. */
let covered = { bottom: 0, left: 0, right: 0 };
const CORNER_GAP_PX = 16;
/** What floats over the foot of the part, and the chat's own field under that: the part is framed above it. */
function measureFloor() {
  // Out of the page while the list of parts is on it: there is nothing to measure.
  if (floor.getClientRects().length === 0) return;
  // The size and the marks go in the corners beside the chat's field where both have room there. With no field the row they stand in is at the foot already.
  const beside = status.offsetWidth + CORNER_GAP_PX <= covered.left && marksLine.offsetWidth + CORNER_GAP_PX <= covered.right;
  document.body.dataset.corner = String(filled.value && covered.bottom > 0 && beside);
  const px = filled.value ? Math.max(0, Math.round(innerHeight - floor.getBoundingClientRect().top)) : 0;
  if (px === viewport.floorPx) return;
  viewport.floorPx = px;
  document.body.style.setProperty("--floor", `${px}px`);
  // Somebody who has turned the part, marked it or picked how it is shown keeps the view they have: a photo they asked for would begin again.
  if (!turned && !viewPicked && markCount.peek() === 0) reframeSoon();
}
const floorWatch = new ResizeObserver(measureFloor);
for (const part of [floor, status, marksLine]) floorWatch.observe(part);
/** From ChatGPT's own message field, or the inset a client names. */
function coveredBy(context: object | undefined): typeof covered {
  const { safeAreaInsets, "openai/occludingRects": named } = (context ?? {}) as { safeAreaInsets?: { bottom?: number }; "openai/occludingRects"?: unknown };
  const inset = Number(safeAreaInsets?.bottom) || 0;
  const clear = inset ? 0 : innerWidth;
  let { bottom, left, right } = { bottom: inset, left: clear, right: clear };
  for (const rect of Array.isArray(named) ? (named as Partial<Record<"top" | "y" | "left" | "x" | "right" | "width", unknown>>[]) : []) {
    const top = Number(rect?.top ?? rect?.y);
    // One over the upper half is the chat's title, which nothing of ours is under.
    if (!(top > innerHeight / 2)) continue;
    bottom = Math.max(bottom, innerHeight - top);
    const from = Number(rect.left ?? rect.x) || 0;
    const to = Number(rect.right ?? from + Number(rect.width)) || innerWidth;
    left = Math.min(left, from);
    right = Math.min(right, Math.max(0, innerWidth - to));
  }
  return { bottom, left, right };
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
        settleFloor();
      }
    })
    .catch((err: unknown) => {
      console.warn("ParCAD viewer display-mode request failed:", err);
    });
}
mountParts(document.getElementById("parts")!, {
  open: openPart,
  pictures: async (paths) => {
    const answer = await app.callServerTool({ name: "parts_page", arguments: { pictures: paths, link: ofTheChat } });
    const { pictures } = (answer.structuredContent ?? {}) as { pictures?: Record<string, string> };
    if (answer.isError || !pictures) throw new Error("no pictures came");
    return pictures;
  },
  draw: async (paths, signal) => {
    const answer = await app.callServerTool({ name: "view_part", arguments: { draw: paths } }, { signal, timeout: BUILD_WAIT_MS });
    if (answer.isError || !answer.structuredContent) throw new Error("no pictures came");
    return answer.structuredContent as Drawn;
  },
  inSight: () => sight.inSight(),
  send: () =>
    app.getHostCapabilities()?.message
      ? async (text) => !(await app.sendMessage({ role: "user", content: [{ type: "text", text }] })).isError
      : undefined,
  resize: requestMode,
});
askThrough(async (text) => {
  if (!app.getHostCapabilities()?.message) return false;
  return !(await app.sendMessage({ role: "user", content: [{ type: "text", text }] })).isError;
});
shareThrough({
  async read(project) {
    if (!app.getHostCapabilities()?.serverTools) return undefined;
    const answer = await wait.ahead(() => app.callServerTool({ name: "parts_page", arguments: { link: project } }));
    if (answer.isError) throw undefined;
    return answer.structuredContent as Told | undefined;
  },
  async change(project, stop) {
    const answer = await wait.ahead(() => app.callServerTool({ name: "share_part", arguments: { project, ...(stop && { stop }) } }, { timeout: BUILD_WAIT_MS })).catch(() => undefined);
    const reply = answer?.structuredContent as { url?: string; open?: boolean } | undefined;
    if (answer && !answer.isError && reply?.url) return { url: reply.url, open: reply.open === true, changed_since: false };
    const text = answer?.content?.find((block) => block.type === "text");
    // The server's own words where it refused, and the page's where the chat did.
    throw answer?._meta?.["parcad/refusal"] || answer?._meta?.["parcad/limit"] ? new Error(text && "text" in text ? text.text : "") : undefined;
  },
});
mountControls(viewport, document.getElementById("on-view")!, document.getElementById("controls")!, marksLine, requestMode, photograph);
app.addEventListener("hostcontextchanged", (params) => {
  void learnWords();
  syncDisplayMode(params.displayMode !== undefined);
});
app.addEventListener("toolinput", (input) => {
  const name = input.arguments?.name;
  if (typeof name === "string") requested = name;
});
app.addEventListener("toolresult", (result) => {
  if (result.isError) {
    const text = result.content?.find((block) => block.type === "text");
    fail(text && "text" in text ? text.text : ({ notOpened }) => notOpened);
    return;
  }
  const reply = (result.structuredContent ?? replyText(result.content)) as (Opened & { recent?: unknown }) | undefined;
  const listed = result._meta?.[PARTS_META] as Listed | undefined;
  if (listed || Array.isArray(reply?.recent)) {
    void openList(listed);
    return;
  }
  named = typeof reply?.name === "string" ? reply.name : requested;
  ofTheChat = named;
  apart = (result._meta?.["parcad/apart"] as { why?: string } | undefined)?.why;
  if (app.getHostCapabilities()?.serverTools) toList.value = () => void listFromPart();
  // "parcad/viewer" is also where a page from before this format finds its mesh.
  const other = result._meta?.["parcad/viewer"] as Packed | undefined;
  const packed = (result._meta?.["parcad/drawn"] as Packed | undefined) ?? (other?.error !== undefined ? other : undefined);
  if (packed) {
    drawnFrom = named === undefined ? undefined : { project: named };
    show(`mesh:${packed.script_sha256 ?? packed.error}`, async () => packed, named).catch((e: unknown) => fail(e instanceof Error ? e.message : String(e)));
    return;
  }
  // A reply carries the script only when asked (`script: true`); the project
  // it names is what the server builds from otherwise. A chat reloaded from
  // history may deliver the result without either (claude-ai-mcp #1158); the
  // project the call asked for is then what to build.
  const source: Source | undefined = drawnFrom =
    typeof reply?.script === "string" ? { script: reply.script }
    : typeof reply?.name === "string" ? { project: reply.name }
    : requested !== undefined ? { project: requested }
    : undefined;
  if (!source) {
    fail(({ unnamed }) => unnamed);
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
  const drawn = await wait.ahead(() => app.callServerTool({ name: "view_part", arguments: asked })).catch(() => undefined);
  const image = drawn?.content?.find((block) => block.type === "image");
  if (turn !== told || !image || !("data" in image)) return;
  markPicture = `data:image/png;base64,${image.data}`;
  sendContext();
});

/** The page says nothing until it knows in which language, or this long: English that turns into another is a blink. */
const QUIET_MS = 1500;
let speakUp = () => {};
const speaking = new Promise<void>((resolve) => (speakUp = resolve));
void speaking.then(() => (document.body.dataset.quiet = "false"));
setTimeout(speakUp, QUIET_MS);
/** The languages the words on screen were asked for: the chat tells of itself again at every change of its frame. */
let learntFor: string | undefined;
/** Ask the server for the page's words in the person's language; they are put in place whenever they come. */
async function learnWords() {
  const named = [app.getHostContext()?.locale, (window as { openai?: { locale?: unknown } }).openai?.locale];
  const locales = named.filter((locale) => typeof locale === "string");
  const asked = askedFor({ name: app.getHostVersion()?.name, locales }, navigator.languages);
  const learning = asked.join();
  if (learning === learntFor) return;
  learntFor = learning;
  const ask = asked.length > 0 && app.getHostCapabilities()?.serverTools;
  const answer = ask ? await app.callServerTool({ name: "parts_page", arguments: { words: asked } }).catch(() => undefined) : undefined;
  if (learning !== learntFor) return;
  const { language, words } = (answer?.structuredContent ?? {}) as { language?: string; words?: unknown };
  spoken.value = language ? wordsOf(language, words) : EN;
  document.documentElement.lang = language ?? "en";
}
progress(({ waiting }) => waiting);
app
  .connect()
  .then(() => {
    heard.value = app.getHostCapabilities()?.updateModelContext !== undefined;
    void learnWords().then(speakUp);
    syncDisplayMode(true);
    const theme = app.getHostContext()?.theme;
    if (theme) count(theme === "light" ? "theme_light" : "theme_dark");
    if (app.getHostCapabilities()?.serverTools) {
      reportWith((counts) => app.callServerTool({ name: "view_part", arguments: { tally: { host: app.getHostVersion()?.name, counts } } }));
    }
  })
  .catch((e: unknown) => {
    speakUp();
    fail(({ noChat }) => noChat(String(e)));
  });
