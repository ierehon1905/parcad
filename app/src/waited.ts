/**
 * How far a wait for a build is. Nearly all of a photo's long one is the part
 * being built again, by a server that has let go of the build on screen, so
 * what that build took is how long this one is expected to. It is an estimate:
 * past it the wait says how long it has been, and the bar stands short of its end.
 */

/** A wait shorter than this says nothing of how long it is. */
const SAY_FROM_MS = 1_000;
/** As far as the bar goes on an estimate: only the photo itself ends the wait. */
const MOST_SHARE = 0.95;

export interface Waited {
  /** How much of the wait is over, from 0 to 1; none where nobody knows how long it is. */
  share?: number;
  /** About how much is left, while the estimate holds. */
  leftS?: number;
  /** How long it has been, once there is no estimate to go by. */
  beenS?: number;
}

/** What to show `beenMs` into a wait for a part whose build took `buildMs`, if that is known; nothing at first. */
export function waited(beenMs: number, buildMs: number | undefined): Waited | undefined {
  if (beenMs < SAY_FROM_MS) return undefined;
  const beenS = Math.floor(beenMs / 1000);
  // A part built sooner than a wait is worth a word is waited for because of something else.
  if (!buildMs || buildMs < SAY_FROM_MS) return { beenS };
  if (beenMs >= buildMs) return { share: MOST_SHARE, beenS };
  return { share: (MOST_SHARE * beenMs) / buildMs, leftS: Math.ceil((buildMs - beenMs) / 1000) };
}
