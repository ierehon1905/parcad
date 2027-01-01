/** A wait with its time: how long is left, or how long it has been. Mounted when the wait begins. */

import { useEffect, useState } from "preact/hooks";

import { waited } from "../waited";
import { words } from "../words";
import { Waiting } from "./components/Waiting";

const EVERY_MS = 200;

/** `buildMs` is what the part's build took, where that is known. */
export function TimedWait({ label, buildMs }: { label: string; buildMs?: number }) {
  const [beenMs, setBeen] = useState(0);
  useEffect(() => {
    const from = performance.now();
    const ticking = setInterval(() => setBeen(performance.now() - from), EVERY_MS);
    return () => clearInterval(ticking);
  }, []);
  const { secondsLeft, secondsSoFar } = words.value;
  const now = waited(beenMs, buildMs);
  const far = now && (now.leftS !== undefined ? secondsLeft(now.leftS) : secondsSoFar(now.beenS!));
  return <Waiting label={label} far={far} bar={now !== undefined} share={now?.share} />;
}

export const PhotoWait = ({ buildMs }: { buildMs: number | undefined }) => <TimedWait label={words.value.photoSetup} buildMs={buildMs} />;
