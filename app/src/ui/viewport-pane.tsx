/**
 * The viewport, and the few panels that float over it.
 *
 * three.js is the second island: it owns a canvas, a render loop and a
 * raycaster, so this component gives it one empty `<div>` and then leaves it
 * alone. Everything else here — the view tools, the inspector, the source
 * target — is ordinary markup reading the signals the viewport's callbacks
 * write. Nothing durable floats over the part: what was measured is under
 * Problems, beside Code (`ui/problems.tsx`), and what moves is in a row under
 * the view.
 *
 * The layout claim worth stating, because it is the one that changed: the right
 * edge is a *column*. The controls that decide what you are looking at sit at
 * the top of it and the inspector for whatever you are pointing at stacks under
 * them, so the two never fight for the same corner and the inspector's arrival
 * pushes nothing sideways.
 */

import { useEffect, useRef } from "preact/hooks";

import * as engine from "../engine";
import * as flagged from "../flagged";
import * as madeBy from "../made-by";
import * as standing from "../standing";
import * as S from "../state";
import { Viewport } from "../viewport";
import { ViewBar } from "./components/ViewBar";
import { EntityInspector } from "./entity-inspector";
import { KernelLoading } from "./kernel-loading";
import { MovementRows } from "./movement-rows";
import { PartArriving } from "./part-arriving";
import { PhotoCanvas, PhotoTools } from "./photo-pane";
import { PrintSwitch } from "./print-switch";
import { TargetPreview } from "./target-preview";
import { ViewTools } from "./view-tools";

export function ViewportPane() {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!host.current) return;

    const viewport = new Viewport(host.current, {
      onFaceHover: (face) => {
        S.hoveredFace.value = face && { face: face.face, triangles: face.triangles };
      },
      onFaceClick: (face) => {
        const hovered = S.hoveredFace.value;
        S.selectedFace.value =
          face !== undefined && hovered?.face === face ? hovered : undefined;
      },
      onPoint: madeBy.point,
      onCommandClick: madeBy.commandClick,
      onHover: (edge) => {
        S.hoveredEdge.value = edge;
        engine.highlightTreatmentForEdge(edge);
      },
      onSelect: (edge) => {
        S.selectedEdge.value = edge;
        engine.focusTreatmentForEdge(edge);
      },
      onVertexHover: (vertex) => {
        S.hoveredVertex.value = vertex;
        if (vertex) engine.highlightTreatmentForEdge(undefined);
      },
      onVertexSelect: (vertex) => {
        S.selectedVertex.value = vertex;
        if (vertex) engine.focusTreatmentForEdge(undefined);
      },
    });

    S.viewportRef.current = viewport;
    // Handle for poking at the scene from the console during development.
    (window as unknown as Record<string, unknown>).__viewport = viewport;
    const stopFlagged = flagged.watch();
    const stopStanding = standing.watch();

    return () => {
      stopFlagged();
      stopStanding();
      viewport.dispose();
      S.viewportRef.current = undefined;
    };
  }, []);

  return (
    // In a narrow window the part is above the editor pane, at a height that leaves the pane the larger share;
    // while a phone's keyboard is up over the assistant it has whatever the field leaves (`state.askingOnPhone`).
    <section
      class={`flex flex-col flex-1 min-w-0 max-md:order-first max-md:min-h-0 ${
        S.codeVisible.value && !S.askingOnPhone.value ? "max-md:flex-none max-md:h-[40%]" : ""
      }`}
    >
      <div class="relative isolate flex-1 min-h-0">
        <div id="viewport" ref={host} class="absolute inset-0" />
        <PartArriving />
        {/* A photo of the part before is taken down as another is opened: its own picture stands there while it is built. */}
        {S.photoView.value && S.ownSnapshot.value && <PhotoCanvas />}

        {/* What you are looking at along the top, and under it what describes the thing you are pointing at. */}
        <div class="pointer-events-none absolute inset-x-3.5 top-3.5 flex flex-col gap-2.5 max-md:inset-x-2 max-md:top-2">
          <ViewBar
            shown={
              <div class="pointer-events-auto">
                <PrintSwitch />
              </div>
            }
            tools={
              // A section cuts the part as drawn; on the bed and in a photo there is none to place.
              <div class="pointer-events-auto">
                {S.view.value === "model" && <ViewTools />}
                {S.photoView.value && <PhotoTools />}
              </div>
            }
          />
          <div class="flex items-start justify-between gap-2.5">
            <TargetPreview />
            <div class="pointer-events-auto ml-auto">
              <EntityInspector />
            </div>
          </div>
        </div>
        <KernelLoading />
      </div>
      <Movements />
    </section>
  );
}

/** Under the part and never over it: nothing moves on the bed or in a photo, and a phone's keyboard leaves no room. */
function Movements() {
  if (S.view.value !== "model" || S.askingOnPhone.value || standing.movements.all.value.length === 0) return null;
  return (
    <div class="border-t border-line bg-panel px-2 py-1.5">
      <MovementRows movements={standing.movements} {...(S.narrow.value && { most: 1 })} />
    </div>
  );
}
