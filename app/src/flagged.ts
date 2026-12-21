/**
 * The faces a problem is about, lit on the part: the Problems tab pointing at
 * the viewport.
 *
 * - The pointer over a row: its faces are lit, and shown through the part,
 *   since an overhang is underneath by definition.
 * - A click on the row: they stay lit and the view comes round to face the
 *   first of them. Click it again, or Esc, lets go.
 *
 * A new build numbers its faces afresh, so it lets go too. Machinery, like
 * `made-by.ts`; the drawing is `Viewport.setFlaggedFaces`.
 */

import { effect, signal } from "@preact/signals";

import * as S from "./state";

/** A problem's row and the faces it names, the one its sentence opens with first. */
export interface Flag {
  key: string;
  faces: readonly number[];
}

/** The row that was clicked: what `ProblemRow` draws as held. */
export const held = signal<Flag | undefined>(undefined);
let pointed: Flag | undefined;

/** The pointer is on this row, or on none. */
export function point(flag: Flag | undefined) {
  pointed = flag;
  refresh();
}

/** A click on a row: hold it and face it, or let go of the one held. */
export function toggle(flag: Flag) {
  if (held.value?.key === flag.key) {
    held.value = undefined;
  } else {
    held.value = flag;
    const surface = S.lastFaces.value?.[flag.faces[0]]?.surface;
    if (surface?.kind === "plane" && surface.direction) S.viewportRef.current?.lookOnto(asItStands(flag.faces[0], surface.direction));
  }
  refresh();
}

/** A face's direction as the view has it: turned with its piece when that stands on the bed. */
function asItStands(face: number, direction: readonly [number, number, number]): [number, number, number] {
  const body = S.lastFaces.peek()?.[face]?.body;
  const pieces = S.printView.peek() ? S.snapshot.peek()?.print_layout?.pieces : undefined;
  const pose = pieces?.find((piece) => body !== undefined && piece.bodies.includes(body))?.pose;
  if (!pose) return [...direction];
  const [x, y, z] = direction;
  const row = (r: number) => pose[r * 4] * x + pose[r * 4 + 1] * y + pose[r * 4 + 2] * z;
  return [row(0), row(1), row(2)];
}

function refresh() {
  const flag = pointed ?? held.value;
  if (flag || !S.printView.peek()) {
    const faces = flag?.faces ?? [];
    S.viewportRef.current?.setFlaggedFaces(faces.slice(0, 1), faces.slice(1));
    return;
  }
  // On the bed, what hangs is what there is to see: lit with nobody pointing at its row.
  const check = S.snapshot.peek()?.print_check;
  const hanging = [...(check?.failed ?? []), ...(check?.flagged ?? [])].filter((finding) => finding.kind === "overhang");
  S.viewportRef.current?.setFlaggedFaces([], hanging.flatMap((finding) => finding.faces ?? []));
}

/** Start listening: Esc, and every new build. Returns the way to stop. */
export function watch(): () => void {
  const key = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !held.value) return;
    held.value = undefined;
    refresh();
  };
  window.addEventListener("keydown", key);
  const rebuilt = effect(() => {
    void S.lastFaces.value;
    pointed = undefined;
    held.value = undefined;
  });
  const onTheBed = effect(() => {
    void S.printView.value;
    void S.snapshot.value;
    // Set after the new geometry, which draws with nothing lit.
    void S.lastFaces.value;
    refresh();
  });
  return () => {
    window.removeEventListener("keydown", key);
    onTheBed();
    rebuilt();
  };
}
