/**
 * Model, Print or Photo: the same part as it is used, its pieces on the
 * printer's bed, or a photograph of it where the host takes them. A way of
 * looking at whichever variant is on screen, so it is on the view and not
 * beside the part's name, where the variants are. What it does to the bodies
 * is `standing.ts`.
 */

import { useEffect } from "preact/hooks";

import { photosOffered } from "../backend";
import { lookForCard, missingHere, tracedHere } from "../photo-here";
import * as photo from "../photo-view";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { SEGMENT_TROUGH, Toggle } from "./components/Toggle";
import { tip } from "./tooltip";

export function PrintSwitch() {
  useEffect(() => {
    void photosOffered().then((offer) => {
      photo.offer.value = offer;
      lookForCard();
    });
  }, []);

  const printed = S.snapshot.value?.print_layout !== undefined;
  const photographed = S.snapshot.value !== undefined && (photo.offer.value?.live || tracedHere.value);
  const missing = S.snapshot.value === undefined ? undefined : missingHere.value;
  if (!printed && !photographed && !missing) return null;
  const show = (view: typeof S.view.value) => {
    if (view === S.view.peek()) return;
    S.view.value = view;
    if (view !== "model") {
      // The section's own control goes with this press, before its effect could say so.
      S.sectionAxis.value = "";
      S.viewportRef.current?.setSection();
    }
  };
  return (
    <Glass variant="hud" layout="p-1 text-tiny">
      <div class={SEGMENT_TROUGH} role="group" aria-label="View">
        <Toggle size="segment" pressed={S.view.value === "model"} onClick={() => show("model")} {...tip({ title: "Model", text: "The part as it is used." })}>
          <span class="px-1">Model</span>
        </Toggle>
        {printed && (
          <Toggle
            size="segment"
            pressed={S.printView.value}
            onClick={() => show("print")}
            {...tip({ title: "Print", text: "Its pieces on your printer's bed, the way they print. One that does not fit is red. The slicer places them." })}
          >
            <span class="px-1">Print</span>
          </Toggle>
        )}
        {photographed && (
          <Toggle
            size="segment"
            pressed={S.photoView.value}
            onClick={() => show("photo")}
            {...tip({ title: "Photo", text: "Lit and photographed as you turn it. It sharpens once you stop." })}
          >
            <span class="px-1">Photo</span>
          </Toggle>
        )}
        {missing && (
          <Toggle size="segment" off pressed={false} {...tip({ title: "Photo", text: missing })}>
            <span class="px-1">Photo</span>
          </Toggle>
        )}
      </div>
    </Glass>
  );
}
