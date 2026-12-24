/**
 * The viewport, and the few panels that float over it.
 *
 * three.js is the second island: it owns a canvas, a render loop and a
 * raycaster, so this component gives it one empty `<div>` and then leaves it
 * alone. Everything else here — the view tools, the inspector, the source
 * target — is ordinary markup reading the signals the viewport's callbacks
 * write. Nothing durable floats over the part: what was measured is under
 * Problems, beside Code (`ui/problems.tsx`).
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
import * as S from "../state";
import { Viewport } from "../viewport";
import { EntityInspector } from "./entity-inspector";
import { KernelLoading } from "./kernel-loading";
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

    return () => {
      stopFlagged();
      viewport.dispose();
      S.viewportRef.current = undefined;
    };
  }, []);

  return (
    // In a narrow window the part is above the editor pane, at a height that leaves the pane the larger share;
    // while a phone's keyboard is up over the assistant it has whatever the field leaves (`state.askingOnPhone`).
    <section
      class={`@container relative flex-1 min-w-0 max-md:order-first max-md:min-h-0 ${
        S.codeVisible.value && !S.askingOnPhone.value ? "max-md:flex-none max-md:h-[40%]" : ""
      }`}
    >
      <div id="viewport" ref={host} class="absolute inset-0" />
      {S.photoView.value && <PhotoCanvas />}

      {/* Everything that changes what you are looking at, and then everything
          that describes what you are pointing at, down one edge. */}
      <div class="absolute top-3.5 right-3.5 flex flex-col items-end gap-2.5 max-md:top-2 max-md:right-2">
        {/* A section cuts the part as drawn; on the bed and in a photo there is none to place. */}
        {S.view.value === "model" && <ViewTools />}
        {S.photoView.value && (
          // Too narrow for both, the choices go under the switch between the views.
          <div class="@max-[570px]:mt-[50px]">
            <PhotoTools />
          </div>
        )}
        <EntityInspector />
      </div>

      <div class="absolute top-3.5 left-3.5 flex flex-col items-start gap-2.5 max-md:top-2 max-md:left-2">
        <PrintSwitch />
        <TargetPreview />
      </div>
      <KernelLoading />
    </section>
  );
}
