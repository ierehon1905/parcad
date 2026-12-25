/**
 * What the viewport shows of the open part until the part itself is drawn: its
 * last picture, and over it each body as the kernel finishes it.
 *
 * `ui/part-arriving.tsx` draws the picture. A part drawn sooner than
 * `SHOWN_AFTER_MS` never shows either: most parts build faster than a picture
 * can fade in and out.
 */

import { computed, effect, signal } from "@preact/signals";
import * as THREE from "three";
import * as backend from "./backend";
import { type ArrivingBody, bodyGeometry } from "./drawable";
import type { ProjectPart } from "./project-list";
import * as S from "./state";
import { spanBox } from "./viewport-helpers";

export const SHOWN_AFTER_MS = 300;
/** How long the picture takes to fade off the part; `part-arriving.tsx` fades it over the same. */
export const FADE_MS = 400;

/** The open part's picture; no `url` until it is fetched and the wait is long enough to show it. */
export const picture = signal<{ path: string; url?: string } | undefined>(undefined);

/** The open part has yet to be drawn, and its build has not failed. */
export const waiting = computed(
  () => S.openPath.value !== undefined && S.drawnPath.value !== S.openPath.value && !S.errorText.value,
);

/** The wait has gone on for `SHOWN_AFTER_MS`. */
export const late = signal(false);

/** Bodies of the part are on screen. */
export const begun = signal(false);

/** The box the camera was last put to frame while bodies arrived. */
let framed: S.Bounds | undefined;

/** Whether the view needs no framing for a part that fills `bounds`: bodies of it are up, and it is framed or in the user's hands. */
export function framedFor(bounds: S.Bounds): boolean {
  if (!begun.peek() || !framed) return false;
  const { min, max } = framed;
  const near = Math.hypot(max.x - min.x, max.y - min.y, max.z - min.z) / 1000;
  const same = (a: S.Bounds["min"], b: S.Bounds["min"]) => Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z) <= near;
  return S.viewportRef.current?.steered === true || (same(min, bounds.min) && same(max, bounds.max));
}

/** Between two askings for more bodies, for the ones finished together to be drawn together. */
const TOGETHER_MS = 80;

/** The box the part's picture was framed on: where the camera has to stand for the two to agree. */
function pictureFrame(part: ProjectPart | undefined): S.Bounds | undefined {
  const box = part?.thumbnail?.framed;
  if (!box || picture.peek()?.path !== part.path) return undefined;
  const [x, y, z, toX, toY, toZ] = box;
  return { min: { x, y, z }, max: { x: toX, y: toY, z: toZ } };
}

/**
 * Draw each body of the evaluation sent as `name` as soon as the host has it,
 * until `whole` is settled or the part has been left. `discard` takes down the
 * part they replace. Not on a printer's bed, in a photo or cut open, where a
 * body is drawn otherwise than it arrives.
 */
export async function bodiesUntil(name: string, whole: Promise<unknown>, left: () => boolean, discard: () => void): Promise<void> {
  let over = false;
  const settled = whole.then(
    () => void (over = true),
    () => void (over = true),
  );
  const pause = (ms: number) => Promise.race([settled, new Promise((resolve) => setTimeout(resolve, ms))]);
  await pause(SHOWN_AFTER_MS);
  const part = S.projects.peek()?.parts.find((part) => part.path === S.openPath.peek());
  const grown = new THREE.Box3();
  let seen = 0;
  let first = true;
  while (!over && !left() && S.view.peek() === "model" && !S.sectionAxis.peek()) {
    const bodies = await backend.arriving<ArrivingBody>(name, seen).catch(() => undefined);
    const viewport = S.viewportRef.current;
    if (!bodies || over || left() || !viewport) return;
    for (const body of bodies) {
      const geometry = bodyGeometry(body);
      grown.union(spanBox(geometry, { start: 0, count: body.indices.length / 3 }));
      seen++;
      if (part?.hidden?.includes(body.name)) continue;
      const known = pictureFrame(part);
      const box = known ?? { min: grown.min.clone(), max: grown.max.clone() };
      if (first) {
        discard();
        // A picture that does not say where it was framed cannot have a body stood on it.
        if (!known) takeDown();
        viewport.setBackdrop(!known);
      }
      viewport.arrive(geometry, box);
      begun.value = true;
      if (first || (!known && !viewport.steered)) {
        viewport.frameAll(box);
        framed = box;
      }
      first = false;
    }
    await pause(TOGETHER_MS);
  }
}

const release = (url: string | undefined | null) => void (url?.startsWith("blob:") && URL.revokeObjectURL(url));

function takeDown() {
  release(picture.peek()?.url);
  picture.value = undefined;
  begun.value = false;
  S.viewportRef.current?.setBackdrop(true);
}

/**
 * Follow the open part: its picture up while it is waited for, and down once it
 * has faded, or at once from under bodies: faded there, its shadow would double the part's own.
 */
export function watch(): () => void {
  return effect(() => {
    const path = S.openPath.value;
    if (!waiting.value || path === undefined) {
      const fading = setTimeout(takeDown, begun.peek() ? 0 : FADE_MS);
      return () => clearTimeout(fading);
    }
    let left = false;
    const longEnough = new Promise<void>((resolve) => {
      setTimeout(() => {
        if (!left) late.value = true;
        resolve();
      }, SHOWN_AFTER_MS);
    });
    if (picture.peek()?.path !== path) takeDown();
    const pictured = S.projects.peek()?.parts.find((part) => part.path === path)?.thumbnail;
    // One still up is of a build that failed just now.
    if (pictured && !picture.peek()?.url) {
      picture.value = { path };
      void Promise.all([backend.projectPreview(path), longEnough]).then(([url]) => {
        if (left) return release(url);
        if (url) picture.value = { path, url };
        else takeDown();
      });
    }
    return () => {
      left = true;
      late.value = false;
    };
  });
}
