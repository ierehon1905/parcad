/**
 * The part as a photo that follows the camera. While the part turns, each
 * frame is small and quick; at rest the same view fills in, at the screen's
 * own resolution, until a longer wait would change nothing.
 *
 * The picture lies over the model's own canvas, which keeps the camera and
 * takes the pointer as in every other view.
 */

import { effect, signal } from "@preact/signals";

import * as backend from "./backend";
import * as S from "./state";
import type { Viewport } from "./viewport";
import type { Eye } from "./viewport-helpers";

export const offer = signal<backend.PhotoOffer | undefined>(undefined);
export const scene = signal("studio");
/** Empty: each body in what its script gives it. */
export const material = signal("");
export const layerLines = signal(false);
export const staged = signal<backend.Staged | undefined>(undefined);
export const failed = signal<string | undefined>(undefined);
/** Nothing more will change until the camera, the part or its dress does. */
export const settled = signal(false);

/** Names this window's renderer to the host, which keeps one for each. */
const WINDOW = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
/** The renderer's own limit (`MAX_SIDE_PX` in crates/parcad-photo). */
const MOST_PX = 2560;
/** The longest a frame may take before turning the part feels heavy. */
const TURNING_MS = 60;
/** What share of each side a turning frame has: each step is about half the pixels of the last. */
const TURNING_SCALES = [1, 0.7, 0.5];
/** What share of each side the processor's draft has: it shows the scene at once, before the photo itself. */
const DRAFT_SCALE = 0.35;
/** A camera still for this long has stopped. */
const RESTED_MS = 120;

/** Where in `TURNING_SCALES` this part on this machine is, learned from how long the frames take. */
let turning = { step: 1, frames: 0 };

/** What the photo is traced on: the choice, unless the card could not do it. */
export const tracedOn = (): backend.Processor => (staged.value?.fell_back ? staged.value.on : (offer.value?.trace_on ?? "gpu"));

/** How the part is dressed, whoever traces it. */
export const dress = () => ({
  scene: scene.value,
  material: material.value || undefined,
  without: [...S.hiddenBodies.value],
  layer_lines: layerLines.value,
});

const dressed = (): backend.PhotoStage => ({ window: WINDOW, trace_on: offer.value?.trace_on ?? "gpu", ...dress() });

const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Draws the photo into `canvas` until the returned stop. */
export function follow(viewport: Viewport, canvas: HTMLCanvasElement): () => void {
  let over = false;
  let movedAt = 0;
  let wake: (() => void) | undefined;
  const stir = () => {
    settled.value = false;
    wake?.();
  };
  const moved = () => {
    movedAt = performance.now();
    // The processor takes one photo of a view at rest: until then the model shows where the camera is.
    if (staged.peek()?.on === "cpu" || offer.peek()?.trace_on === "cpu") canvas.style.opacity = "0";
    stir();
  };
  const until = () => new Promise<void>((done) => (wake = done));

  let asked = 0;
  async function stage(graph: unknown, how: backend.PhotoStage) {
    const mine = ++asked;
    // What is on screen from here is of the part as it was, until the new stage's first picture.
    staged.value = undefined;
    stir();
    try {
      const next = await backend.stagePhoto(graph, how);
      if (mine !== asked || over) return;
      staged.value = next;
      failed.value = undefined;
    } catch (err) {
      if (mine !== asked || over) return;
      staged.value = undefined;
      failed.value = err instanceof Error ? err.message : String(err);
      canvas.style.opacity = "0";
    }
    stir();
  }

  async function draw() {
    let last: { eye: Eye; stage: number; settled: boolean } | undefined;
    let mayStageAgain = true;
    while (!over) {
      const now = staged.peek();
      const rest = RESTED_MS - (performance.now() - movedAt);
      const moving = rest > 0;
      if (!now || (last?.settled && last.stage === now.stage && !moving && same(last.eye, viewport.eye()) && fits(canvas))) {
        await until();
        continue;
      }
      if (moving && now.on === "cpu") {
        await pause(rest);
        continue;
      }
      const eye = viewport.eye();
      const draft = now.on === "cpu" && !(last?.stage === now.stage && same(last.eye, eye));
      const { width, height } = sizeFor(canvas, draft ? DRAFT_SCALE : moving ? TURNING_SCALES[turning.step] : 1);
      const from = performance.now();
      try {
        const looking = backend.lookAtPhoto({ window: WINDOW, stage: now.stage, eye, width, height, moving: moving || draft });
        // The processor takes its time: a view already left, or a part dressed otherwise, is not waited for.
        const frame = now.on === "cpu" ? await Promise.race([looking, until()]) : await looking;
        if (over) return;
        if (!frame) {
          looking.catch(() => undefined);
          continue;
        }
        if (staged.peek() !== now) continue;
        if (moving) learn(performance.now() - from);
        if (frame.image) show(canvas, frame.image);
        settled.value = frame.settled;
        last = { eye, stage: now.stage, settled: frame.settled };
        mayStageAgain = true;
      } catch (err) {
        if (over) return;
        if (staged.peek() !== now) continue;
        staged.value = undefined;
        // Once: a renderer let go while nobody looked, or a card that failed, whose next stage is on the processor.
        const graph = S.lastGraph.peek();
        last = undefined;
        if (mayStageAgain && graph) {
          mayStageAgain = false;
          await stage(graph, dressed());
        } else {
          mayStageAgain = true;
          failed.value = err instanceof Error ? err.message : String(err);
          canvas.style.opacity = "0";
        }
      }
    }
  }
  void draw();

  const stops = [
    viewport.onCamera(moved),
    effect(() => {
      const graph = S.lastGraph.value;
      const dress = dressed();
      void offer.value?.trace_on;
      if (graph) void stage(graph, dress);
    }),
  ];
  const resized = new ResizeObserver(stir);
  resized.observe(canvas);

  return () => {
    over = true;
    wake?.();
    stops.forEach((stop) => stop());
    resized.disconnect();
    staged.value = undefined;
    failed.value = undefined;
    settled.value = false;
    backend.letGoOfPhoto(WINDOW);
  };
}

function learn(tookMs: number) {
  turning.frames++;
  // The first frame of a size also sets the denoiser up for it.
  if (turning.frames === 1) return;
  // A step finer doubles the work, so it waits until there is room for that and some over.
  const step = turning.step + (tookMs > TURNING_MS ? 1 : tookMs < TURNING_MS / 2.2 ? -1 : 0);
  if (step !== turning.step && step in TURNING_SCALES) turning = { step, frames: 0 };
}

function sizeFor(canvas: HTMLCanvasElement, scale: number) {
  const width = canvas.clientWidth * devicePixelRatio;
  const height = canvas.clientHeight * devicePixelRatio;
  const fit = scale * Math.min(1, MOST_PX / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * fit)), height: Math.max(1, Math.round(height * fit)) };
}

const fits = (canvas: HTMLCanvasElement) => {
  const full = sizeFor(canvas, 1);
  return canvas.width === full.width && canvas.height === full.height;
};

function same(a: Eye, b: Eye) {
  return a.fovy_deg === b.fovy_deg && [0, 1, 2].every((k) => a.position[k] === b.position[k] && a.direction[k] === b.direction[k]);
}

function show(canvas: HTMLCanvasElement, image: ImageData) {
  if (canvas.width !== image.width || canvas.height !== image.height) {
    canvas.width = image.width;
    canvas.height = image.height;
  }
  canvas.getContext("2d")?.putImageData(image, 0, 0);
  canvas.style.opacity = "1";
}

/** The picture on screen as a PNG. */
export async function keep(picture: () => Promise<Blob | null>) {
  const png = await picture();
  if (!png) return;
  const project = S.openPath.peek();
  const leaf = project?.split("/").pop()?.replace(/\.(parcad|js)$/, "") || "part";
  try {
    S.setStatus(`photo saved as ${await backend.keepPhoto(png, project, `${leaf}-photo`)}`);
  } catch (err) {
    S.setStatus(`the photo was not saved: ${err instanceof Error ? err.message : err}`, "failed");
  }
}

export async function traceOn(processor: backend.Processor) {
  const now = offer.peek();
  // Asked for again after the card failed, it is tried again.
  if (!now || (processor === now.trace_on && !staged.peek()?.fell_back)) return;
  offer.value = { ...now, trace_on: processor };
  try {
    await backend.tracePhotosOn(processor);
  } catch (err) {
    S.setStatus(`the choice of ${processor.toUpperCase()} was not kept: ${err instanceof Error ? err.message : err}`, "failed");
  }
}
