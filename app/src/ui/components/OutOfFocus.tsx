/** A part's last picture while the part itself is built: out of focus, a band of focus crossing it, and a bar that says work is going on. */

import { WORKBENCH } from "../../viewport";

const [skyTop, skyBottom] = WORKBENCH.sky;
/** The picture's own sides, faded into the backdrop of a wider pane. */
const SIDES = "linear-gradient(90deg, transparent, black 12%, black 88%, transparent)";
const BAND = "linear-gradient(105deg, transparent 36%, black 46%, black 54%, transparent 64%)";

export function OutOfFocus({ url }: { url: string }) {
  return (
    <div
      aria-hidden="true"
      class="absolute inset-0 overflow-hidden"
      style={{ containerType: "size", background: `linear-gradient(${skyTop}, ${skyBottom})` }}
    >
      <div class="absolute left-1/2 top-1/2 h-[100cqmin] aspect-[4/3] -translate-x-1/2 -translate-y-1/2" style={{ maskImage: SIDES }}>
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
