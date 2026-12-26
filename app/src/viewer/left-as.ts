/**
 * How a part was being photographed when the page went away. Claude's app
 * throws a chat's page away as the person looks at another chat, and loads it
 * anew when they are back: without this the photo they left would be the
 * model again. Kept by the browser for as long as its window is open, on the
 * person's own machine; a chat that gives its pages no storage opens on the
 * model, as it always did.
 */

import type { Dress } from "../photo-tracer";

const KEY = "parcad:photographed";
/** Come back to later, the part is met afresh. */
const FOR_MS = 60 * 60 * 1000;

type Look = Pick<Dress, "scene" | "material" | "layer_lines">;
interface Left {
  part: string;
  look: Look;
  at: number;
}
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** Reading the property itself throws where a page may keep nothing. */
function store(): Store | undefined {
  try {
    return sessionStorage;
  } catch {
    return undefined;
  }
}

export function photographing(part: string, look: Look, now = Date.now(), kept = store()) {
  try {
    kept?.setItem(KEY, JSON.stringify({ part, look, at: now } satisfies Left));
  } catch {
    // A full store loses the view, never the photo.
  }
}

export function noLonger(kept = store()) {
  kept?.removeItem(KEY);
}

export function leftAs(part: string, now = Date.now(), kept = store()): Look | undefined {
  try {
    const left = JSON.parse(kept?.getItem(KEY) ?? "null") as Left | null;
    return left?.part === part && now - left.at < FOR_MS ? left.look : undefined;
  } catch {
    return undefined;
  }
}
