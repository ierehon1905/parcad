/**
 * How the bodies stand in the window's view: as drawn, moved along the part's
 * movements, or in pieces on the printer's bed. Machinery, like `flagged.ts`:
 * the row under the view is `ui/movement-rows.tsx`, the switch over it
 * `ui/print-switch.tsx`.
 */

import { effect, untracked } from "@preact/signals";

import { slidersOf, travelPoses } from "./motion";
import { Movements } from "./movements";
import { standAsDrawn, standOnBed } from "./print-view";
import * as S from "./state";

export const movements = new Movements();

/** Follow the build, the view and the movements until stopped. */
export function watch(): () => void {
  // Plain effects, which run at once: `useSignalEffect` waits a frame, and that frame shows the part assembled.
  const stops = [effect(readMovements()), effect(stand()), effect(move), effect(makeRoom)];
  return () => stops.forEach((stop) => stop());
}

/**
 * The movements of the build on screen. An edit's build is drawn before its
 * checks are measured, and until they are the ones it had last stand in, so
 * the row under the part does not go and come back at every keystroke.
 */
function readMovements() {
  let part: string | undefined;
  let checks: S.EvaluationSnapshot["checks"];
  return () => {
    const snapshot = S.snapshot.value;
    const waiting = S.measuring.value.some((pending) => pending.field === "checks");
    const again = snapshot !== undefined && S.drawnPath.value === part;
    part = S.drawnPath.value;
    if (!again || snapshot.checks || !waiting) checks = snapshot?.checks;
    movements.show(slidersOf({ mechanism: snapshot?.mechanism, movements: snapshot?.movements, checks }), again);
  };
}

function stand() {
  // The view goes round the bodies only when what they stand on changes, never on an edit.
  let onBed = false;
  return () => {
    // Set last of a build, once its bodies are in the scene.
    void S.lastFaces.value;
    const viewport = S.viewportRef.current;
    const snapshot = S.snapshot.value;
    if (!viewport || !snapshot) return;
    const bodies = snapshot.named_bodies?.map((body) => body.name) ?? [""];
    const layout = snapshot.print_layout;
    const print = S.printView.value && layout !== undefined;
    if (print) standOnBed(viewport, layout, bodies, S.hiddenBodies.value);
    else {
      standAsDrawn(viewport, bodies, S.hiddenBodies.value);
      untracked(() => movements.pose(viewport));
    }
    if (print !== onBed) viewport.lookAgain();
    onBed = print;
  };
}

/** Nothing moves on the bed or in a photo. */
function move() {
  if (S.view.value !== "model") return movements.stop();
  const viewport = S.viewportRef.current;
  if (viewport) movements.pose(viewport);
}

/** The ground under everything the part reaches as it moves, so it stays put while a movement plays. */
function makeRoom() {
  void S.lastFaces.value;
  S.viewportRef.current?.setTravel(travelPoses(movements.all.value));
}
