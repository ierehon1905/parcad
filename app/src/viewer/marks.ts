/**
 * The faces a person points at on the part, for the assistant to read.
 *
 * A click marks the face under it, Shift adds to the marks (and a drag with
 * Shift held paints across faces), a click off the part or Esc clears them.
 * There is no marking mode to forget about: the gestures that mark are not the
 * ones that turn the part. What is marked goes to the model through
 * `ui/update-model-context`, by the numbers `list_entities` calls faces.
 */

import { computed, effect, signal } from "@preact/signals";

import type { FaceSummary } from "../state";
import type { Viewport } from "../viewport";
import { count } from "./tally";

/** What a face is, by kernel face number, from the build the viewer drew. */
const faces = signal<FaceSummary[]>([]);
const part = signal("");
export const marked = signal<readonly number[]>([]);
/** Whether the chat passes the page's word on to the model at all. */
export const heard = signal(false);
export const markCount = computed(() => marked.value.length);

/** A drag paints only once it has moved this far: a Shift-click is a click. */
const PAINT_SLOP_PX = 4;
/** Marks are told once the hand stops, not once per face a drag crosses. */
const TELL_AFTER_MS = 350;

/** Hands the marks to the model's context: the sentence, or nothing once none are marked. */
type Tell = (text: string | undefined) => void;

/** Wire the marks to the part's canvas, its highlight and the model's context. */
export function mountMarks(viewport: Viewport, stage: HTMLElement, tell: Tell) {
  effect(() => viewport.setLitFaces(marked.value));
  let told: ReturnType<typeof setTimeout> | undefined;
  let lastTold: string | undefined;
  effect(() => {
    const text = marked.value.length ? describe(marked.value) : undefined;
    clearTimeout(told);
    told = setTimeout(() => {
      if (text === lastTold) return;
      lastTold = text;
      tell(text);
    }, TELL_AFTER_MS);
  });

  let painting: { x: number; y: number; moved: boolean } | undefined;
  const onCanvas = (target: EventTarget | null) => target instanceof HTMLCanvasElement;
  // Capture: the orbit has to be held before the canvas's own listener starts a turn.
  stage.addEventListener(
    "pointerdown",
    (event) => {
      if (!event.shiftKey || !onCanvas(event.target)) return;
      painting = { x: event.clientX, y: event.clientY, moved: false };
      viewport.holdOrbit(true);
    },
    true,
  );
  stage.addEventListener("pointermove", (event) => {
    if (!painting) return;
    if (!painting.moved && Math.hypot(event.clientX - painting.x, event.clientY - painting.y) < PAINT_SLOP_PX) return;
    painting.moved = true;
    const face = viewport.pointed();
    if (face !== undefined && !marked.value.includes(face)) {
      marked.value = [...marked.value, face];
      count("face_marked");
    }
  });
  const stop = () => {
    if (!painting) return;
    painting = undefined;
    viewport.holdOrbit(false);
  };
  window.addEventListener("pointerup", stop);
  window.addEventListener("pointercancel", stop);
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && marked.value.length) clearMarks();
  });
}

/** A click on the part: mark the face under it, add or take it away with Shift, clear off the part. */
export function clickFace(face: number | undefined, adding: boolean) {
  if (face === undefined) {
    if (!adding && marked.value.length) clearMarks();
    return;
  }
  if (!adding) {
    marked.value = [face];
    count("face_marked");
    return;
  }
  if (marked.value.includes(face)) {
    marked.value = marked.value.filter((f) => f !== face);
    return;
  }
  marked.value = [...marked.value, face];
  count("face_marked");
}

/** A new part: its faces, and no marks carried over from the last one. */
export function markOn(name: string, partFaces: FaceSummary[] | undefined) {
  part.value = name;
  faces.value = partFaces ?? [];
  marked.value = [];
}

export function clearMarks() {
  marked.value = [];
  count("marks_cleared");
}

const mm = (n: number) => (Math.abs(n) < 0.05 ? "0" : n.toFixed(1));
const point = ([x, y, z]: [number, number, number]) => `(${mm(x)}, ${mm(y)}, ${mm(z)})`;

/** The axis a direction lies along, as a sign and a letter where it is one; otherwise the vector. */
function along([x, y, z]: [number, number, number]): string {
  const axes: [number, string][] = [[x, "x"], [y, "y"], [z, "z"]];
  const main = axes.find(([v]) => Math.abs(Math.abs(v) - 1) < 1e-3);
  return main ? `${main[0] > 0 ? "+" : "−"}${main[1]}` : `(${x.toFixed(2)}, ${y.toFixed(2)}, ${z.toFixed(2)})`;
}

/** One face in words a model can act on: what it is, where, and the id list_entities gives it. */
function faceWords(face: number): string {
  const summary = faces.value[face];
  if (!summary) return `face@${face}`;
  const { kind, direction, radius } = summary.surface;
  const shape =
    kind === "plane" && direction ? `a plane facing ${along(direction)}`
    : radius !== undefined && direction ? `a ${kind} of radius ${mm(radius)} mm along ${along(direction)}`
    : `a ${kind} surface`;
  const body = summary.body ? ` on body '${summary.body}'` : "";
  return `face@${face}: ${shape}, ${summary.area_mm2.toFixed(1)} mm², centred at ${point(summary.centroid)} mm${body}`;
}

function describe(faceNumbers: readonly number[]): string {
  const name = part.value ? `'${part.value}'` : "the part";
  const count = faceNumbers.length === 1 ? "one face" : `${faceNumbers.length} faces`;
  return (
    `The user marked ${count} of ${name} in the viewer; "this" or "here" in their next message most likely means ${faceNumbers.length === 1 ? "it" : "them"}. ` +
    `Ids as list_entities names them, of this build only: ${faceNumbers.map(faceWords).join("; ")}.`
  );
}
