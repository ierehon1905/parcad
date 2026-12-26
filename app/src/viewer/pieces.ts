/**
 * A photo's scene too long for one reply of a chat, fetched in several
 * (crates/parcad-host/src/in_pieces.rs). A piece that does not come is asked
 * for again, and those that came are never asked for twice, however often the
 * photo is: a chat may lose an answer on its way.
 */

import type { PackedPhoto } from "../photo-tracer";

export interface Asking {
  /** The photo with its first piece, which also has the server make the others again. */
  first(): Promise<PackedPhoto>;
  piece(of: string, at: number): Promise<string>;
  /** Settles when the page is where a person sees it: a call out of sight may be lost again. */
  inSight(): Promise<void>;
  pause(ms: number): Promise<unknown>;
  /** How much of it is here, from 0 to 1. */
  says(share: number): void;
}

/** Asked for at once: what a chat adds to each answer passes while the other is on its way. */
const AT_ONCE = 2;
/** The wait before asking again, longer each time; after the last the photo says why it stopped. */
const AGAIN_AFTER_MS = [500, 2_000, 5_000];

/** The pieces of the last photo, for one asked for again after it stopped. */
let kept: { of: string; scene: (string | undefined)[] } | undefined;

export async function whole(asking: Asking): Promise<PackedPhoto> {
  const photo = await patiently(asking.first, asking);
  if (!photo.rest) return photo;
  const { of, pieces } = photo.rest;
  if (kept?.of !== of) kept = { of, scene: Array<string | undefined>(pieces).fill(undefined) };
  const { scene } = kept;
  scene[0] = photo.scene;
  let over = false;
  const says = () => {
    if (!over) asking.says(scene.filter((piece) => piece !== undefined).length / pieces);
  };
  says();

  const missing = scene.flatMap((piece, at) => (piece === undefined ? [at] : []));
  const ask = async (at: number, again: boolean) => {
    // A server that let the scene go, or was started anew, makes it again for its first piece.
    if (again && (await asking.first()).rest?.of !== of) throw new Changed();
    return asking.piece(of, at);
  };
  const lane = async () => {
    for (let at = missing.shift(); at !== undefined; at = missing.shift()) {
      const next = at;
      scene[next] = await patiently((again) => ask(next, again), asking);
      says();
    }
  };
  try {
    await Promise.all(Array.from({ length: AT_ONCE }, lane));
  } catch (err) {
    // The other lane keeps the piece it is waiting for, and is not heard over what went wrong.
    over = true;
    missing.length = 0;
    if (err instanceof Changed) return whole(asking);
    throw err;
  }
  kept = undefined;
  return { ...photo, scene: scene.join(""), rest: undefined };
}

/** The part was saved between two pieces: those of the one before are of no use. */
class Changed extends Error {}

/** Said by the server, in words for the person: asking again would bring the same. */
export class Refused extends Error {}

async function patiently<T>(ask: (again: boolean) => Promise<T>, { inSight, pause }: Asking): Promise<T> {
  for (let tried = 0; ; tried++) {
    try {
      return await ask(tried > 0);
    } catch (err) {
      const wait = AGAIN_AFTER_MS[tried];
      if (err instanceof Changed || err instanceof Refused || wait === undefined) throw err;
      await pause(wait);
      await inSight();
    }
  }
}
