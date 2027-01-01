/**
 * Draw every part's picker thumbnail that is missing or stale, in the background.
 *
 * The host says which are stale — each `preview.png` carries the digest of the
 * script it shows — and this window draws them with its own scene, one part at
 * a time and only while nobody is typing or building. That is the whole cost
 * bound: a folder of a thousand stale parts is a thousand idle builds in a
 * row, never two at once. The open part is not built at all when the viewport
 * is showing a build of the script on disk. A part that fails to build or draw
 * is not retried until its script changes. Where every build is counted against
 * the user's budget (`backend.buildsAreCounted`), that picture of the open part
 * is the only one drawn: a card is not worth a build its owner did not ask for.
 */

import { effect, signal } from "@preact/signals";
import * as backend from "./backend";
import { boundsOf, geometryOf } from "./drawable";
import { heldBuild, quietForMs } from "./engine";
import type { ProjectPart } from "./project-list";
import * as S from "./state";
import type { Evaluated } from "./state";
import { type Geometry, Viewport } from "./viewport";

/** Bump when the thumbnail's camera or scene changes, and every card redraws. */
const THUMBNAIL_LOOK = 2;

let still: Viewport | undefined;

/**
 * The part as its picker card shows it: the viewport's scene, framed from the
 * default angle, drawn off screen. One viewport serves every card, so a folder
 * of a thousand parts is a thousand frames and still one WebGL context.
 */
function drawThumbnail(geo: Geometry, bounds: S.Bounds): string {
  still ??= new Viewport(document.createElement("div"), {}, false);
  still.setGeometry(geo, bounds);
  still.frameAll(bounds);
  const png = still.snapshot();
  still.clearPart();
  return png;
}

/** Quiet this long before a draw starts: a pause in typing, not the end of it. */
const IDLE_MS = 1500;

/** Digests drawn since the listing was read, by path, so a card can show one before the next listing. */
export const drawn = signal<ReadonlyMap<string, string>>(new Map());

/** `path@digest` for the parts that did not build or draw, which wait for an edit. */
const failed = new Set<string>();
let drawing = false;
let timer: number | undefined;

/** What the card's picture on disk is of, to tell when to fetch it again; undefined when there is none. */
export function pictureKey(part: ProjectPart): string | undefined {
  const fresh = drawn.value.get(part.path);
  if (fresh) return `${fresh}/${THUMBNAIL_LOOK}`;
  return part.thumbnail ? `${part.thumbnail.source}/${part.thumbnail.look}` : undefined;
}

const isSettled = (part: ProjectPart) =>
  !part.bundle || failed.has(`${part.path}@${part.source}`) || drawn.peek().get(part.path) === part.source;

function isStale(part: ProjectPart): boolean {
  if (isSettled(part)) return false;
  return part.thumbnail?.source !== part.source || part.thumbnail?.look !== THUMBNAIL_LOOK;
}

/** A picture that does not say where it was framed, which no body can be stood on while the part is next built. */
const isUnframed = (part: ProjectPart) => !isSettled(part) && part.thumbnail?.framed === null;

/** The next picture to draw, and what of when that is on screen already. */
async function nextPicture(): Promise<{ part: ProjectPart; built?: Shown } | undefined> {
  const parts = S.projects.peek()?.parts ?? [];
  // The open part first: it is the one just edited, and the one the picker opens on.
  const open = parts.find((part) => part.path === S.openPath.peek());
  const built = open && (await heldBuild(open.path, open.source));
  if (open && built && (isStale(open) || isUnframed(open))) return { part: open, built };
  if (backend.buildsAreCounted) return undefined;
  const part = open && isStale(open) ? open : parts.find(isStale);
  return part && { part };
}

function later(ms: number) {
  window.clearTimeout(timer);
  timer = window.setTimeout(step, ms);
}

interface Shown {
  geometry: Geometry;
  bounds: S.Bounds;
}

const shownAs = (built: Evaluated): Shown => ({ geometry: geometryOf(built), bounds: boundsOf(built.snapshot) });

async function step() {
  if (drawing) return;
  const quiet = quietForMs();
  if (quiet < IDLE_MS) return later(IDLE_MS - quiet);

  drawing = true;
  const next = await nextPicture();
  if (!next) return void (drawing = false);
  const { part } = next;
  try {
    const built = next.built ?? shownAs(await backend.buildProject<Evaluated>(part.path));
    const png = drawThumbnail(built.geometry, built.bounds);
    if (!png) throw new Error("the thumbnail drew nothing");
    // Refused if part.js changed since the listing: the next listing has it stale again.
    const { min, max } = built.bounds;
    const framed = [min.x, min.y, min.z, max.x, max.y, max.z];
    await backend.saveProjectPreview(part.path, png, part.source, THUMBNAIL_LOOK, framed);
    // As the next listing will say it: opened again before then, its bodies are stood on this picture.
    part.thumbnail = { source: part.source, look: THUMBNAIL_LOOK, framed };
    drawn.value = new Map(drawn.peek()).set(part.path, part.source);
  } catch (e) {
    console.warn(`parcad: no thumbnail for ${part.path}`, e);
    failed.add(`${part.path}@${part.source}`);
    // The host refuses an empty picture, which is what a scene draws once its WebGL context is lost: the next card gets a new one.
    still?.dispose();
    still = undefined;
  } finally {
    drawing = false;
  }
  later(0);
}

/** Start drawing whenever the listing changes; returns the stop. */
export function watchThumbnails(): () => void {
  const stop = effect(() => {
    S.projects.value;
    drawn.value = new Map();
    later(IDLE_MS);
  });
  // The open part's build is a picture already paid for, and it lands after the listing did.
  const stopBuilt = effect(() => {
    S.snapshot.value;
    later(IDLE_MS);
  });
  return () => {
    stop();
    stopBuilt();
    window.clearTimeout(timer);
  };
}
