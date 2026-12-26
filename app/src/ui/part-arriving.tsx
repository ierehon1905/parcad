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
import { OutOfFocus } from "./components/OutOfFocus";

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
      class={`pointer-events-none absolute inset-0 transition-opacity ease-out ${under ? "-z-10" : waiting ? "" : "opacity-0"}`}
      style={{ transitionDuration: `${arriving.FADE_MS}ms` }}
    >
      <OutOfFocus url={url} />
    </div>
  );
}
