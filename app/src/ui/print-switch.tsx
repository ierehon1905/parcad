/**
 * Model or Print: the same part as it is used, or its pieces on the printer's
 * bed. A way of looking at whichever variant is on screen, so it is on the
 * view and not beside the part's name, where the variants are.
 */

import { useSignalEffect } from "@preact/signals";
import { useRef } from "preact/hooks";

import { standAsDrawn, standOnBed } from "../print-view";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { SEGMENT_TROUGH, Toggle } from "./components/Toggle";
import { tip } from "./tooltip";

export function PrintSwitch() {
  /** What the bodies stand as now: the view goes round them only when that changes, never on an edit. */
  const standing = useRef(false);
  // three.js is not reactive: this is the seam, run again for a new build, which draws every body afresh.
  useSignalEffect(() => {
    void S.lastFaces.value;
    const viewport = S.viewportRef.current;
    const snapshot = S.snapshot.value;
    if (!viewport || !snapshot) return;
    const bodies = snapshot.named_bodies?.map((body) => body.name) ?? [""];
    const layout = snapshot.print_layout;
    const print = S.printView.value && layout !== undefined;
    if (print) standOnBed(viewport, layout, bodies, S.hiddenBodies.value);
    else standAsDrawn(viewport, bodies, S.hiddenBodies.value);
    if (print !== standing.current) viewport.lookAgain();
    standing.current = print;
  });

  if (!S.snapshot.value?.print_layout) return null;
  const show = (print: boolean) => {
    if (print === S.printView.peek()) return;
    S.printView.value = print;
    if (print) S.sectionAxis.value = "";
  };
  return (
    <Glass variant="hud" layout="px-2 py-2 text-tiny">
      <div class={SEGMENT_TROUGH} role="group" aria-label="View">
        <Toggle size="segment" pressed={!S.printView.value} onClick={() => show(false)} {...tip({ title: "Model", text: "The part as it is used." })}>
          <span class="px-1">Model</span>
        </Toggle>
        <Toggle
          size="segment"
          pressed={S.printView.value}
          onClick={() => show(true)}
          {...tip({ title: "Print", text: "Its pieces on your printer's bed, the way they print. One that does not fit is red. The slicer places them." })}
        >
          <span class="px-1">Print</span>
        </Toggle>
      </div>
    </Glass>
  );
}
