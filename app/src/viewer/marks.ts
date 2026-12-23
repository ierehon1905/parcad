/**
 * The spots a person points at on the part, for the assistant to read.
 *
 * A click pins the spot under it: the exact point, and the face, edge or
 * corner it lands on. Shift adds a pin instead of replacing them. A drag with
 * Shift held draws: a loop marks the surface inside it, an open stroke the
 * surface along it. Everything drawn is laid on the surface point by point and
 * hangs on its body, so it stays put as the part turns and moves with a
 * motion. A click off the part or Esc clears them. What is marked goes to the
 * model through `ui/update-model-context` (`mark-words.ts`), with a picture of
 * the marks where the chat takes one.
 */

import { computed, effect, signal } from "@preact/signals";
import * as THREE from "three";

import type { FaceSummary } from "../state";
import type { Viewport } from "../viewport";
import { dispose, dome, line, number, patch } from "./mark-drawing";
import { brushSamples, loopOf, loopTriangles, pathLength, patches, resample, trailRuns, type Point3, type Screen, type Spot } from "./mark-geometry";
import { describe, type Area, type Pin } from "./mark-words";
import { count } from "./tally";

/** What an area is drawn with, beside what it says. */
interface Drawn {
  /** Its line, in runs that each lie on one body. */
  runs: Spot[][];
  /** How wide the line is on screen where it was drawn. */
  widthPx: number;
  /** A loop's inside, as triangles per body. */
  patches: Map<string, number[]>;
}

type Mark = Pin | (Area & Drawn);

/** What a face is, by kernel face number, from the build the viewer drew. */
let faces: readonly FaceSummary[] = [];
let part = "";
/** The part's diagonal, which a pin's size is a share of. */
let partSize = 100;
export const marks = signal<readonly Mark[]>([]);
/** Whether the chat passes the page's word on to the model at all. */
export const heard = signal(false);
export const markCount = computed(() => marks.value.length);

/** A press that moves less than this is a click. */
const CLICK_SLOP_PX = 5;
/** Half the width of a painted stroke, on screen where it is drawn. */
const BRUSH_PX = 14;
/** A loop's outline, as wide as this on screen where it is drawn. */
const OUTLINE_PX = 3;
/** How far apart on screen a drawn line is laid on the surface. */
const TRAIL_STEP_PX = 3;
/** How far apart on screen a loop's inside is sampled. */
const FILL_STEP_PX = 5;
/** A pin's dome, as a share of the part's diagonal. */
const PIN_RADIUS_OF_DIAGONAL = 0.014;
/** Marks are told once the hand stops. */
const TELL_AFTER_MS = 350;

/** Hands the marks to the model's context: the sentence and a picture of them, or nothing once none are marked. */
type Tell = (text: string | undefined, picture: Picture | undefined) => void;

/** What the host draws the marks from (`marked_view`): the side the person looked from, and each mark's points, numbered as here. */
export interface Picture {
  toward: Point3;
  marks: ({ kind: "pin"; at: Point3; number: number } | { kind: "line"; points: Point3[]; closed: boolean; breaks: number[]; number: number })[];
}

/** Wire the marks to the part's canvas, their drawing on the part, and the model's context. */
export function mountMarks(viewport: Viewport, stage: HTMLElement, tell: Tell) {
  // Marks are only added at the end or all taken away, so each is hung once, on the body and in the pose it was made in.
  const hung = new Map<Mark, () => void>();
  effect(() => {
    const now = new Set(marks.value);
    for (const [mark, takeDown] of hung) {
      if (now.has(mark)) continue;
      takeDown();
      hung.delete(mark);
    }
    marks.value.forEach((mark, i) => {
      if (!hung.has(mark)) hung.set(mark, hang(viewport, mark, i + 1));
    });
  });

  let told: ReturnType<typeof setTimeout> | undefined;
  let lastTold: string | undefined;
  effect(() => {
    const text = marks.value.length ? describe(marks.value, faces, part) : undefined;
    clearTimeout(told);
    told = setTimeout(() => {
      if (text === lastTold) return;
      lastTold = text;
      // A pin's words are exact; a picture only says where a drawn area's edge runs, which no list of faces does.
      const drawn = marks.value.some((mark) => mark.kind === "area");
      tell(text, text && drawn ? pictureOf(viewport, marks.value) : undefined);
    }, TELL_AFTER_MS);
  });

  const ink = inkLayer(stage);
  let press: { drawing: boolean; path: Screen[] } | undefined;
  // Capture: the orbit has to be held before the canvas's own listener starts a turn.
  stage.addEventListener(
    "pointerdown",
    (event) => {
      if (!(event.target instanceof HTMLCanvasElement) || event.button !== 0) return;
      press = { drawing: event.shiftKey, path: [[event.clientX, event.clientY]] };
      if (event.shiftKey) viewport.holdOrbit(true);
    },
    true,
  );
  stage.addEventListener("pointermove", (event) => {
    if (!press?.drawing) return;
    press.path.push([event.clientX, event.clientY]);
    ink.show(press.path);
  });
  window.addEventListener("pointerup", (event) => {
    if (!press) return;
    const { drawing, path } = press;
    press = undefined;
    if (drawing) viewport.holdOrbit(false);
    ink.show([]);
    const [x, y] = path[0]!;
    if (Math.hypot(event.clientX - x, event.clientY - y) < CLICK_SLOP_PX && pathLength(path) < CLICK_SLOP_PX * 2) {
      pinAt(viewport, x, y, event.shiftKey);
    } else if (drawing) {
      drawArea(viewport, path);
    }
  });
  window.addEventListener("pointercancel", () => {
    if (press?.drawing) viewport.holdOrbit(false);
    press = undefined;
    ink.show([]);
  });
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && marks.value.length) clearMarks();
  });
}

function pinAt(viewport: Viewport, x: number, y: number, adding: boolean) {
  const hit = viewport.entityAt(x, y);
  if (!hit) {
    if (!adding && marks.value.length) clearMarks();
    return;
  }
  const { corner, edge, ...surface } = hit;
  const pin: Pin = { kind: "pin", spot: { ...surface, point: corner?.point ?? surface.point }, edge, corner };
  marks.value = adding ? [...marks.value, pin] : [pin];
  count("pin_placed");
}

/** A stroke drawn with Shift held, laid on the surface: its line, and a loop's inside. */
function drawArea(viewport: Viewport, path: Screen[]) {
  const loop = loopOf(path);
  const circled = loop !== undefined;
  const spotAt = askedOnce(viewport);
  const runs = trailRuns(resample(loop ? [...loop, loop[0]!] : path, TRAIL_STEP_PX).map(spotAt), TRAIL_STEP_PX);
  const inside = loop ? loopTriangles(loop, FILL_STEP_PX, triangulate) : [];
  const sampled = circled ? inside.flat() : brushSamples(path, BRUSH_PX, FILL_STEP_PX * 2);
  const covers = [...new Set(sampled.map(spotAt))].filter((spot): spot is Spot => spot !== undefined);
  if (!covers.length) return;
  const widthPx = circled ? OUTLINE_PX : BRUSH_PX * 2;
  const along = runs.flat().map((spot) => spot.point);
  marks.value = [...marks.value, { kind: "area", circled, covers, along, runs, widthPx, patches: patches(inside, spotAt) }];
  count("area_drawn");
}

/** The marks as the host draws them, from the side the person is looking at now. */
function pictureOf(viewport: Viewport, all: readonly Mark[]): Picture {
  const { azimuthDeg, elevationDeg } = viewport.lookingFrom();
  const [az, el] = [azimuthDeg, elevationDeg].map((deg) => (deg * Math.PI) / 180) as [number, number];
  const toward: Point3 = [Math.sin(az) * Math.cos(el), -Math.cos(az) * Math.cos(el), Math.sin(el)];
  return {
    toward,
    // A loop drawn round the outside of the part has no line on it to send.
    marks: all.flatMap((mark, i): Picture["marks"] =>
      mark.kind === "pin"
        ? [{ kind: "pin" as const, at: mark.spot.point, number: i + 1 }]
        : mark.circled && mark.runs.length
          ? [loopOutline(mark.runs, i + 1)]
          : mark.runs.map((run) => ({ kind: "line" as const, points: run.map((spot) => spot.point), closed: false, breaks: [], number: i + 1 })),
    ),
  };
}

/** A loop as one outline round its region, its runs end to end, with a break wherever it left the surface between them. */
function loopOutline(runs: Spot[][], number: number): Picture["marks"][number] {
  const points: Point3[] = [];
  const breaks: number[] = [];
  for (const run of runs) {
    points.push(...run.map((spot) => spot.point));
    breaks.push(points.length - 1);
  }
  if (runs.length === 1) breaks.length = 0;
  return { kind: "line", points, closed: true, breaks, number };
}

/** The surface under each screen point, asked once: a loop's triangles share their corners. */
function askedOnce(viewport: Viewport) {
  const known = new Map<string, Spot | undefined>();
  return ([x, y]: Screen): Spot | undefined => {
    const key = `${x.toFixed(2)},${y.toFixed(2)}`;
    if (!known.has(key)) known.set(key, viewport.surfaceAt(x, y));
    return known.get(key);
  };
}

function triangulate(outline: Screen[]): [number, number, number][] {
  return THREE.ShapeUtils.triangulateShape(outline.map(([x, y]) => new THREE.Vector2(x, y)), []) as [number, number, number][];
}

/** Hang a mark on the bodies it lies on, numbered; gives back what takes it down. */
function hang(viewport: Viewport, mark: Mark, n: number): () => void {
  const pieces: [string, THREE.Object3D][] = [];
  const radius = partSize * PIN_RADIUS_OF_DIAGONAL;
  if (mark.kind === "pin") {
    pieces.push([mark.spot.body, dome(mark.spot, radius)]);
    pieces.push([mark.spot.body, number(n, above(mark.spot, radius * 1.6))]);
  } else {
    for (const [body, triangles] of mark.patches) pieces.push([body, patch(triangles)]);
    for (const run of mark.runs) pieces.push([run[0]!.body, line(run, mark.widthPx * run[0]!.mmPerPixel, mark.circled)]);
    const middle = mark.covers[Math.floor(mark.covers.length / 2)]!;
    pieces.push([middle.body, number(n, above(middle, radius * 1.6))]);
  }
  const takeDowns = pieces.map(([body, object]) => viewport.overlay(body, object));
  return () => {
    takeDowns.forEach((takeDown) => takeDown());
    pieces.forEach(([, object]) => dispose(object));
  };
}

function above(spot: Spot, by: number): THREE.Vector3 {
  return new THREE.Vector3(...spot.point).addScaledVector(new THREE.Vector3(...spot.normal), by);
}

/** The stroke under the pointer while it is drawn, on screen over the part. */
function inkLayer(stage: HTMLElement) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "pointer-events-none absolute inset-0 size-full stroke-mark");
  const polyline = document.createElementNS("http://www.w3.org/2000/svg", "polyline");
  polyline.setAttribute("fill", "none");
  polyline.setAttribute("stroke-width", "3");
  polyline.setAttribute("stroke-linecap", "round");
  polyline.setAttribute("stroke-linejoin", "round");
  svg.append(polyline);
  stage.append(svg);
  return {
    show(path: readonly Screen[]) {
      const box = stage.getBoundingClientRect();
      polyline.setAttribute("points", path.map(([x, y]) => `${x - box.left},${y - box.top}`).join(" "));
    },
  };
}

/** A new part: its faces, and no marks carried over from the last one. */
export function markOn(name: string, partFaces: FaceSummary[] | undefined, diagonalMm: number) {
  part = name;
  faces = partFaces ?? [];
  partSize = diagonalMm;
  marks.value = [];
}

export function clearMarks() {
  marks.value = [];
  count("marks_cleared");
}
