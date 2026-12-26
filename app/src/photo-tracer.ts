/// <reference types="@webgpu/types" />
/**
 * The part as a photo that follows the camera, traced on the graphics card of
 * whoever looks. The server sends the part on its stage, as every other photo
 * of ParCAD's is set up (`parcad_photo::world`); this page adds the camera and
 * runs the same shader the desktop does.
 *
 * The picture lies over the model's own canvas, which keeps the camera and
 * takes the pointer as in every other view.
 */

import { decompress } from "fzstd";

import traceSource from "../../crates/parcad-photo/src/trace.wgsl?raw";
import type { DressOffer } from "./ui/photo-dress";
import type { Viewport } from "./viewport";
import type { Eye } from "./viewport-helpers";
import cleanSource from "./photo-clean.wgsl?raw";
import shownSource from "./photo-shown.wgsl?raw";

export const PHOTO_FORMAT = "parcad-photo/2";

/** `Layout` in crates/parcad-photo/src/wire.rs. */
interface Layout {
  nodes: number;
  triangles: number;
  vertices: number;
  low: number[];
  step: number;
  lengths: number[];
}

/** `view_part`'s reply for a photo: `viewer_photo` in crates/parcad-host/src/viewer_pack.rs. */
export interface PackedPhoto {
  format: string;
  still: string;
  sky_turns: boolean;
  layout: Layout;
  scene: string;
  /** Where `scene` is only the first piece of it: what the others are asked for by (crates/parcad-host/src/in_pieces.rs, viewer/pieces.ts). */
  rest?: { of: string; pieces: number };
  offers: DressOffer;
}

/** How the part is photographed: `photo::Dress` in crates/parcad-host. */
export interface Dress {
  scene: string;
  /** Each body in what its script gives it, where this is left out. */
  material?: string;
  layer_lines: boolean;
  without: string[];
}

export interface Photographer {
  /** Photographs the part so; the last asked for is the one that stays. */
  take(dress: Dress): void;
  stop(): void;
}

/** `Params` in trace.wgsl, by where each field starts, in floats. */
const EYE = 0;
const FORWARD = 4;
const RIGHT = 8;
const UP = 12;
const CENTRE_RADIUS = 16;
const FLOOR = 20;
const SURROUNDINGS = 32;
const SIZE_SAMPLES = 36;
const PARAMS_FLOATS = 44;
/** The shader's bindings the buffers go to, in the order they are packed. */
const BUFFERS_AT = [1, 2, 3, 4, 5, 6, 8];
const FILM_AT = 7;
/** A pixel's light, colour and normal, each a sum of four floats. */
const FILM_BYTES_A_PIXEL = 48;

/** From here a longer wait would change nothing anyone sees. */
const MOST_SAMPLES = 256;
/** Work handed over at once: longer, and the page around the photo stutters. */
const SUBMIT_MS = 24;
/** A camera still for this long has stopped. */
const RESTED_MS = 120;
/** A picture of the view at rest is shown from this many samples: fewer are rougher than what the turning part left. */
const SHOWN_FROM = 4;
/** How far each smoothing pass reaches, in pixels: together they cover a circle some 60 across. The last is written where the first was. */
const REACHES = [1, 2, 4, 8, 16];
/** A light and its noise: four floats a pixel, twice, for the passes to write by turns. */
const LIGHT_BYTES_A_PIXEL = 16;
/** A still picture is smoothed and shown no more often than this: the time is better spent on samples. */
const SHOW_EVERY_MS = 90;
/** The least share of each side a turning frame has. */
const LEAST_SCALE = 0.25;
/** Samples a pixel of a turning frame gets, where its size can give way for them. */
const TURNING_SAMPLES = 2;
/** The camera is lifted to this share of the part's radius over the floor: under it is only the floor's back. */
const OVER_FLOOR = 0.03;

let device: Promise<GPUDevice | undefined> | undefined;

/** The graphics card, or nothing where the page is given none: then there is no photo to offer. */
export function card(): Promise<GPUDevice | undefined> {
  device ??= open().catch(() => undefined);
  return device;
}

async function open() {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter || adapter.info?.isFallbackAdapter) return undefined;
  const { maxStorageBufferBindingSize, maxBufferSize } = adapter.limits;
  const opened = await adapter.requestDevice({ requiredLimits: { maxStorageBufferBindingSize, maxBufferSize } });
  void opened.lost.then(() => (device = undefined));
  return opened;
}

/** Where to go for a photo when `card` finds none, for the browser this is. */
export function whyNoCard({ userAgent, maxTouchPoints }: { userAgent: string; maxTouchPoints: number }): string {
  // An iPad calls itself a Mac, and every browser on one is Safari inside.
  if (/iPhone|iPad/.test(userAgent) || (/Macintosh/.test(userAgent) && maxTouchPoints > 1)) return "It needs iOS 26 or newer.";
  if (/Chrom(e|ium)\//.test(userAgent)) return "It needs the graphics card, and this browser gives pages none. Look for graphics acceleration in its settings.";
  if (/Macintosh/.test(userAgent) && /Safari\//.test(userAgent)) return "It needs Chrome, or Safari on macOS 26 or newer.";
  return "This browser cannot draw it. It needs Chrome.";
}

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

interface World {
  still: Float32Array<ArrayBuffer>;
  skyTurns: boolean;
  buffers: Uint8Array<ArrayBuffer>[];
}

/** As `NORMAL_STEPS` in wire.rs. */
const NORMAL_STEPS = 2047;
const NODE_WORDS = 8;
const TRIANGLE_FLOATS = 12;
const NORMAL_FLOATS = 9;

/** The scene's buffers from the wire, which crates/parcad-photo/src/wire.rs writes and explains. */
export function unpack(packed: PackedPhoto): World {
  const { nodes: nodeCount, triangles, vertices, low, step, lengths } = packed.layout;
  const bytes = decompress(bytesOf(packed.scene));
  let at = 0;
  /** `count` numbers written as all their lowest bytes, then all the next. */
  const numbers = (count: number, byteCount: number): Uint32Array<ArrayBuffer> => {
    const values = new Uint32Array(count);
    for (let byte = 0; byte < byteCount; byte++) {
      for (let i = 0; i < count; i++) values[i]! |= bytes[at + i]! << (8 * byte);
      at += count;
    }
    return values;
  };
  const held = numbers(nodeCount, 1);
  const back = numbers(3 * triangles, 3);
  const material = numbers(triangles, 2);
  const flat = numbers(triangles, 3);
  const changes = [3, 3, 3, 2, 2].map((byteCount) => numbers(vertices, byteCount));
  const words = numbers(lengths.reduce((sum, length) => sum + length, 0) / 4, 4);

  /** Which vertex each corner is, and where each vertex lies on the grid: a new one is so far from the corner before it. */
  const corners = new Uint32Array(3 * triangles);
  const grid = changes.map(() => new Int32Array(vertices));
  let met = 0;
  for (let i = 0; i < corners.length; i++) {
    corners[i] = met - back[i]!;
    if (back[i] !== 0) continue;
    for (let k = 0; k < 5; k++) {
      const change = changes[k]![met]!;
      grid[k]![met] = (i > 0 ? grid[k]![corners[i - 1]!]! : 0) + ((change >>> 1) ^ -(change & 1));
    }
    met++;
  }
  const places = new Float32Array(3 * vertices);
  const facing = new Float32Array(3 * vertices);
  for (let v = 0; v < vertices; v++) {
    for (let axis = 0; axis < 3; axis++) places[3 * v + axis] = low[axis]! + grid[axis]![v]! * step;
    facing.set(folded(grid[3]![v]! / NORMAL_STEPS, grid[4]![v]! / NORMAL_STEPS), 3 * v);
  }

  const drawn = new Float32Array(TRIANGLE_FLOATS * triangles);
  const normals = new Float32Array(NORMAL_FLOATS * triangles);
  for (let t = 0; t < triangles; t++) {
    const [a, b, c] = [3 * corners[3 * t]!, 3 * corners[3 * t + 1]!, 3 * corners[3 * t + 2]!];
    const to = TRIANGLE_FLOATS * t;
    for (let axis = 0; axis < 3; axis++) {
      drawn[to + axis] = places[a + axis]!;
      drawn[to + 4 + axis] = places[b + axis]! - places[a + axis]!;
      drawn[to + 8 + axis] = places[c + axis]! - places[a + axis]!;
      normals[NORMAL_FLOATS * t + axis] = facing[a + axis]!;
      normals[NORMAL_FLOATS * t + 3 + axis] = facing[b + axis]!;
      normals[NORMAL_FLOATS * t + 6 + axis] = facing[c + axis]!;
    }
    drawn[to + 3] = material[t]!;
    drawn[to + 7] = flat[t]!;
  }

  let from = 0;
  const [materials, quads, sky, tables] = lengths.map((length) => {
    from += length;
    return new Uint8Array(words.buffer, from - length, length);
  });
  const wide = (values: Float32Array<ArrayBuffer> | Uint32Array<ArrayBuffer>) => new Uint8Array(values.buffer);
  const buffers = [wide(tree(held, corners, places)), wide(drawn), wide(normals), materials!, quads!, sky!, tables!];
  return { still: new Float32Array(bytesOf(packed.still).buffer), skyTurns: packed.sky_turns, buffers };
}

/** The way a point of the unfolded octahedron points. */
function folded(x: number, y: number): Three {
  const z = 1 - Math.abs(x) - Math.abs(y);
  if (z >= 0) return unit([x, y, z]);
  return unit([(1 - Math.abs(y)) * (x < 0 ? -1 : 1), (1 - Math.abs(x)) * (y < 0 ? -1 : 1), z]);
}

/** The nodes as the shader walks them (`Node` in bvh.rs), from how many triangles each holds, left child first: 0 is a node of two. */
function tree(held: Uint32Array, corners: Uint32Array, places: Float32Array): Uint32Array<ArrayBuffer> {
  const nodes = new Uint32Array(NODE_WORDS * held.length);
  const boxes = new Float32Array(nodes.buffer);
  const todo = [0];
  let triangle = 0;
  let next = 1;
  for (const count of held) {
    const at = NODE_WORDS * todo.pop()!;
    nodes[at + 7] = count;
    nodes[at + 3] = count > 0 ? triangle : next;
    triangle += count;
    if (count > 0) continue;
    todo.push(next + 1, next);
    next += 2;
  }
  // A node's children come after it, so from the last back every child has its box.
  for (let at = nodes.length - NODE_WORDS; at >= 0; at -= NODE_WORDS) {
    const first = nodes[at + 3]!;
    const count = nodes[at + 7]!;
    for (let axis = 0; axis < 3; axis++) {
      let least = Infinity;
      let most = -Infinity;
      if (count > 0) {
        for (let i = 3 * first; i < 3 * (first + count); i++) {
          const place = places[3 * corners[i]! + axis]!;
          least = Math.min(least, place);
          most = Math.max(most, place);
        }
      } else {
        const [left, right] = [NODE_WORDS * first + axis, NODE_WORDS * (first + 1) + axis];
        least = Math.min(boxes[left]!, boxes[right]!);
        most = Math.max(boxes[left + 4]!, boxes[right + 4]!);
      }
      boxes[at + axis] = least;
      boxes[at + 4 + axis] = most;
    }
  }
  return nodes;
}

type Three = [number, number, number];
const cross = (a: Three, b: Three): Three => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const times = (a: Three, k: number): Three => [a[0] * k, a[1] * k, a[2] * k];
const unit = (a: Three): Three => times(a, 1 / Math.hypot(...a));

/** The shader's parameters with the camera at `eye`, as `World::seen_from` sets them. */
export function seenFrom(world: Pick<World, "still" | "skyTurns">, eye: Eye, width: number, height: number): Float32Array<ArrayBuffer> {
  const params = world.still.slice();
  const forward = unit(eye.direction as Three);
  const right = unit(cross(forward, [0, 0, 1]));
  const up = cross(right, forward);
  const half = Math.tan((eye.fovy_deg * Math.PI) / 360);
  const [x, y, z] = eye.position as Three;
  const lowest = params[FLOOR]! + params[CENTRE_RADIUS + 3]! * OVER_FLOOR;
  params.set([x, y, Math.max(z, lowest)], EYE);
  params.set(forward, FORWARD);
  params.set(times(right, (half * width) / height), RIGHT);
  params.set(times(up, half), UP);
  if (world.skyTurns) {
    const level = Math.hypot(forward[0], forward[1]) || 1;
    params.set([-forward[0] / level, -forward[1] / level], SURROUNDINGS);
  }
  return params;
}

/** The part on the card, and the picture of it so far. */
class Tracer {
  private readonly trace: GPUComputePipeline;
  private readonly show: GPURenderPipeline;
  private readonly params: GPUBuffer;
  private readonly size: GPUBuffer;
  private scene: GPUBuffer[] = [];
  private world!: World;
  private readonly clean: GPUComputePipeline;
  private readonly passes: GPUBuffer[];
  private film: { bytes: number; buffers: GPUBuffer[]; sums: GPUBuffer; trace: GPUBindGroup; clean: GPUBindGroup[]; show: GPUBindGroup } | undefined;
  private seen: Float32Array<ArrayBuffer> = new Float32Array(PARAMS_FLOATS);
  private fresh = true;
  width = 0;
  height = 0;
  samples = 0;
  /** What the last work took, for each sample of each pixel. */
  msEach = 0;
  /** What smoothing and showing took over that, for each pixel. */
  msShown = 0;

  constructor(
    private readonly card: GPUDevice,
    world: World,
    private readonly context: GPUCanvasContext,
  ) {
    const format = navigator.gpu.getPreferredCanvasFormat();
    context.configure({ device: card, format, alphaMode: "opaque" });
    const tracing = card.createShaderModule({ code: traceSource });
    const showing = card.createShaderModule({ code: shownSource });
    this.trace = card.createComputePipeline({ layout: "auto", compute: { module: tracing, entryPoint: "main" } });
    this.clean = card.createComputePipeline({ layout: "auto", compute: { module: card.createShaderModule({ code: cleanSource }), entryPoint: "main" } });
    this.passes = REACHES.map(() => card.createBuffer({ size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST }));
    this.show = card.createRenderPipeline({
      layout: "auto",
      vertex: { module: showing, entryPoint: "corner" },
      fragment: { module: showing, entryPoint: "shown", targets: [{ format }] },
    });
    this.params = card.createBuffer({ size: 4 * PARAMS_FLOATS, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    this.size = card.createBuffer({ size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    this.put(world);
  }

  /** Stands another scene before the camera. What is on screen stays until `look` and `expose` draw the next. */
  put(world: World) {
    for (const buffer of [...this.scene, ...(this.film?.buffers ?? [])]) buffer.destroy();
    this.film = undefined;
    this.world = world;
    this.scene = world.buffers.map((bytes) => {
      const buffer = this.card.createBuffer({ size: bytes.length, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
      this.card.queue.writeBuffer(buffer, 0, bytes);
      return buffer;
    });
  }

  /** The most pixels one picture may have. */
  get mostPixels() {
    return Math.floor(this.card.limits.maxStorageBufferBindingSize / FILM_BYTES_A_PIXEL);
  }

  /** Points the camera, and starts the picture over. */
  look(eye: Eye, width: number, height: number) {
    this.seen = seenFrom(this.world, eye, width, height);
    this.width = width;
    this.height = height;
    this.samples = 0;
    this.fresh = true;
    const bytes = width * height * FILM_BYTES_A_PIXEL;
    if (this.film && this.film.bytes >= bytes) return;
    this.film?.buffers.forEach((buffer) => buffer.destroy());
    const storage = (size: number) => this.card.createBuffer({ size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
    const sums = storage(bytes);
    const lights = [storage(width * height * LIGHT_BYTES_A_PIXEL), storage(width * height * LIGHT_BYTES_A_PIXEL)];
    const bind = (pipeline: GPUComputePipeline | GPURenderPipeline, buffers: [number, GPUBuffer][]) =>
      this.card.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: buffers.map(([binding, buffer]) => ({ binding, resource: { buffer } })) });
    this.film = {
      bytes,
      sums,
      buffers: [sums, ...lights],
      trace: bind(this.trace, [[0, this.params], ...BUFFERS_AT.map((at, i): [number, GPUBuffer] => [at, this.scene[i]!]), [FILM_AT, sums]]),
      clean: this.passes.map((pass, i) => bind(this.clean, [[0, pass], [1, sums], [2, lights[(i + 1) % 2]!], [3, lights[i % 2]!]])),
      show: bind(this.show, [[0, this.size], [1, sums], [2, lights[(REACHES.length - 1) % 2]!]]),
    };
  }

  /** Adds `samples` to every pixel, and shows the picture if it is worth showing. */
  async expose(samples: number, shown: boolean) {
    const film = this.film!;
    const from = performance.now();
    new Uint32Array(this.seen.buffer).set([this.width, this.height, this.samples, samples], SIZE_SAMPLES);
    this.card.queue.writeBuffer(this.params, 0, this.seen);
    const work = this.card.createCommandEncoder();
    if (this.fresh) work.clearBuffer(film.sums);
    this.fresh = false;
    const tracing = work.beginComputePass();
    tracing.setPipeline(this.trace);
    tracing.setBindGroup(0, film.trace);
    tracing.dispatchWorkgroups(Math.ceil(this.width / 8), Math.ceil(this.height / 8));
    tracing.end();
    if (shown) {
      this.passes.forEach((pass, i) => {
        this.card.queue.writeBuffer(pass, 0, new Uint32Array([this.width, this.height, REACHES[i]!, i === 0 ? 1 : 0]));
        const cleaning = work.beginComputePass();
        cleaning.setPipeline(this.clean);
        cleaning.setBindGroup(0, film.clean[i]!);
        cleaning.dispatchWorkgroups(Math.ceil(this.width / 8), Math.ceil(this.height / 8));
        cleaning.end();
      });
      const canvas = this.context.canvas;
      if (canvas.width !== this.width || canvas.height !== this.height) {
        canvas.width = this.width;
        canvas.height = this.height;
      }
      this.card.queue.writeBuffer(this.size, 0, new Uint32Array([this.width, this.height, 0, 0]));
      this.present(work);
    }
    this.card.queue.submit([work.finish()]);
    await this.card.queue.onSubmittedWorkDone();
    this.samples += samples;
    const took = (performance.now() - from) / (this.width * this.height);
    if (shown) this.msShown = Math.max(0, took - this.msEach * samples);
    else this.msEach = took / samples;
    if (!this.msEach) this.msEach = took / samples;
  }

  private present(work: GPUCommandEncoder) {
    const showing = work.beginRenderPass({ colorAttachments: [{ view: this.context.getCurrentTexture().createView(), loadOp: "clear", storeOp: "store" }] });
    showing.setPipeline(this.show);
    showing.setBindGroup(0, this.film!.show);
    showing.draw(3);
    showing.end();
  }

  /** What is on screen, drawn once more for the canvas to read: a frame already shown is gone from it. */
  shownAgain() {
    const work = this.card.createCommandEncoder();
    this.present(work);
    this.card.queue.submit([work.finish()]);
  }

  end() {
    this.film?.buffers.forEach((buffer) => buffer.destroy());
    for (const buffer of [...this.passes, this.params, this.size, ...this.scene]) buffer.destroy();
    this.context.unconfigure();
  }
}

export interface Following {
  /** Goes on with another scene, from where the camera is. */
  wear(packed: PackedPhoto): void;
  stop(): void;
  /** The picture on screen, to keep. */
  png(): Promise<Blob | null>;
  /** What there is so far, for a look from the console. */
  now(): { samples: number; width: number; height: number; ms: number; msSample: number; msShown: number };
}

/** What a photo asks of the page it is on. */
export interface PhotoPage {
  /** Settles when somebody can see the page: nothing is traced for nobody. */
  inSight(): Promise<void>;
  /** Why it could not go on. */
  failed(why: string): void;
  /** Whether a longer wait would change nothing. */
  settled?(yes: boolean): void;
}

/** Draws the photo into `canvas` as the camera goes round, until stopped. */
export function follow(gpu: GPUDevice, packed: PackedPhoto, viewport: Viewport, canvas: HTMLCanvasElement, page: PhotoPage): Following {
  let over = false;
  /** The first reason is the one that says something: what follows it only says that something came before. */
  const giveUp = (why: string) => {
    if (over) return;
    letGo();
    page.failed(why);
  };
  let movedAt = -Infinity;
  let wake: (() => void) | undefined;
  let restedFrom = performance.now();
  let settledMs = 0;
  const stir = () => wake?.();
  const moved = () => {
    movedAt = performance.now();
    stir();
  };
  const context = canvas.getContext("webgpu");
  if (!context) throw new Error("this page may not draw on the graphics card");
  const tracer = new Tracer(gpu, unpack(packed), context);

  let last: { eye: Eye; moving: boolean; width: number; height: number } | undefined;
  async function draw() {
    let shownAt = -Infinity;
    // Before the first frame says how fast this card is, a turning part starts small.
    let scale = 0.5;
    while (!over) {
      await page.inSight();
      if (over) return;
      const eye = viewport.eye();
      const moving = performance.now() - movedAt < RESTED_MS;
      const full = fullSize(canvas, tracer.mostPixels);
      const changed = !last || !same(last.eye, eye) || last.moving !== moving || last.width !== full.width || last.height !== full.height;
      if (changed) {
        page.settled?.(false);
        if (tracer.msEach > 0) scale = Math.min(1, Math.max(LEAST_SCALE, Math.sqrt(SUBMIT_MS / ((tracer.msEach * TURNING_SAMPLES + tracer.msShown) * full.width * full.height))));
        const part = moving ? scale : 1;
        tracer.look(eye, Math.max(1, Math.round(full.width * part)), Math.max(1, Math.round(full.height * part)));
        last = { eye, moving, ...full };
        restedFrom = performance.now();
      }
      if (tracer.samples >= MOST_SAMPLES) {
        if (!settledMs) page.settled?.(true);
        settledMs ||= performance.now() - restedFrom;
        await new Promise<void>((done) => (wake = done));
        continue;
      }
      settledMs = 0;
      const fits = tracer.msEach > 0 ? Math.floor(SUBMIT_MS / (tracer.msEach * tracer.width * tracer.height)) : 1;
      const samples = Math.min(Math.max(1, fits), MOST_SAMPLES - tracer.samples);
      const after = tracer.samples + samples;
      const shown = moving || after >= MOST_SAMPLES || (after >= SHOWN_FROM && (tracer.samples < SHOWN_FROM || performance.now() - shownAt > SHOW_EVERY_MS));
      await tracer.expose(samples, shown);
      if (shown && !over) {
        canvas.style.opacity = "1";
        shownAt = performance.now();
      }
      // The page's own drawing waits on the same card, and gets a turn between.
      await new Promise((next) => setTimeout(next));
    }
  }
  // Tracer is built before this hears anything, but its errors arrive after.
  const refused = ({ error }: GPUUncapturedErrorEvent) => {
    giveUp(error.message);
  };
  gpu.addEventListener("uncapturederror", refused);
  void draw().catch((err: unknown) => {
    giveUp(err instanceof Error ? err.message : String(err));
  });
  void gpu.lost.then((lost) => {
    giveUp(lost.message || "the graphics card stopped");
  });

  const still = viewport.onCamera(moved);
  const resized = new ResizeObserver(stir);
  resized.observe(canvas);
  function letGo() {
    if (over) return;
    over = true;
    stir();
    still();
    resized.disconnect();
    gpu.removeEventListener("uncapturederror", refused);
    canvas.style.opacity = "0";
    tracer.end();
  }
  return {
    wear(next) {
      tracer.put(unpack(next));
      last = undefined;
      stir();
    },
    stop: letGo,
    png() {
      tracer.shownAgain();
      return new Promise((done) => canvas.toBlob(done, "image/png"));
    },
    now: () => ({ samples: tracer.samples, width: tracer.width, height: tracer.height, ms: settledMs || performance.now() - restedFrom, msSample: tracer.msEach * tracer.width * tracer.height, msShown: tracer.msShown * tracer.width * tracer.height }),
  };
}

function fullSize(canvas: HTMLCanvasElement, mostPixels: number) {
  const width = canvas.clientWidth * devicePixelRatio;
  const height = canvas.clientHeight * devicePixelRatio;
  const fit = Math.min(1, Math.sqrt(mostPixels / Math.max(1, width * height)));
  return { width: Math.max(1, Math.floor(width * fit)), height: Math.max(1, Math.floor(height * fit)) };
}

function same(a: Eye, b: Eye) {
  return a.fovy_deg === b.fovy_deg && [0, 1, 2].every((k) => a.position[k] === b.position[k] && a.direction[k] === b.direction[k]);
}
