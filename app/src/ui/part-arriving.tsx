/**
 * The open part's last picture, where the part will stand, until it is drawn (`arriving.ts`).
 *
 * A thumbnail is this viewport's own scene from the angle a part opens at, so
 * in a pane at least as wide as it is high, at the pane's height, it covers the
 * part exactly, and taking it away reads as the picture coming into focus. It
 * is out of focus while it waits because it is of the last save and nothing in
 * it has been measured; a band of focus crossing it says work is going on.
 *
 * Once bodies of the part are drawn it lies under the canvas instead, which
 * draws nothing behind them until the picture is taken away.
 */

import { useEffect } from "preact/hooks";
import * as arriving from "../arriving";
import { WORKBENCH } from "../viewport";

const [skyTop, skyBottom] = WORKBENCH.sky;
/** The picture's own sides, faded into the backdrop of a wider pane. */
const SIDES = "linear-gradient(90deg, transparent, black 12%, black 88%, transparent)";
const BAND = "linear-gradient(105deg, transparent 36%, black 46%, black 54%, transparent 64%)";

export function PartArriving() {
  useEffect(arriving.watch, []);
  const url = arriving.picture.value?.url;
  if (!url) return null;
  const waiting = arriving.waiting.value;
  const under = arriving.begun.value;

  return (
    <div
      id="part-arriving"
      aria-hidden="true"
      class={`pointer-events-none absolute inset-0 overflow-hidden transition-opacity ease-out ${under ? "-z-10" : waiting ? "" : "opacity-0"}`}
      style={{ containerType: "size", background: `linear-gradient(${skyTop}, ${skyBottom})`, transitionDuration: `${arriving.FADE_MS}ms` }}
    >
      <div
        class="absolute left-1/2 top-1/2 h-[100cqmin] aspect-[4/3] -translate-x-1/2 -translate-y-1/2"
        style={{ maskImage: SIDES }}
      >
        <img src={url} alt="" class="absolute inset-0 size-full max-w-none blur-md" />
        <img
          src={url}
          alt=""
          class="absolute inset-0 size-full max-w-none animate-focus-sweep motion-reduce:hidden"
          style={{ maskImage: BAND, maskSize: "300% 100%", maskRepeat: "no-repeat" }}
        />
      </div>
      <div class="absolute inset-x-0 bottom-0 h-1 overflow-hidden">
        <div class="h-full w-1/3 rounded-full bg-accent animate-slide-across motion-reduce:animate-none" />
      </div>
    </div>
  );
}
