/** The wait for a photo: what it is, how long is left, and a bar. Mounted when the wait begins. */

import { useEffect, useState } from "preact/hooks";

import { waited } from "../photo-wait";
import { words } from "../words";
import { ProgressBar } from "./components/ProgressBar";

const EVERY_MS = 200;

/** `buildMs` is what the part's build took, where that is known. */
export function PhotoWait({ buildMs }: { buildMs: number | undefined }) {
  const [beenMs, setBeen] = useState(0);
  useEffect(() => {
    const from = performance.now();
    const ticking = setInterval(() => setBeen(performance.now() - from), EVERY_MS);
    return () => clearInterval(ticking);
  }, []);
  const { photoSetup, secondsLeft, secondsSoFar } = words.value;
  const now = waited(beenMs, buildMs);
  return (
    <div class="flex min-w-[220px] flex-col gap-1.5">
      <div class="flex justify-between gap-3">
        <span>{photoSetup}</span>
        {now && <span class="tabular-nums">{now.leftS !== undefined ? secondsLeft(now.leftS) : secondsSoFar(now.beenS!)}</span>}
      </div>
      {now && <ProgressBar share={now.share} />}
    </div>
  );
}
