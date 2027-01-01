import { afterAll, afterEach, beforeEach, expect, mock, test } from "bun:test";

// backend.ts reads the window once, as it loads, for every test file after it: this is the desktop's, as in engine.test.ts.
const page = globalThis as { window?: unknown; location?: unknown };
page.location = { search: "", hash: "", origin: "tauri://localhost" };
page.window = Object.assign(Object.create(globalThis), { __TAURI_INTERNALS__: {} });

let fetched: string[] = [];
let answer: (path: string) => Promise<string | null> = async (path) => `picture of ${path}`;
const real = await import("./backend");
/** What the host has drawn so far of the build it was asked for. */
let drawnSoFar: { name: string }[] = [];
mock.module("./backend", () => ({
  ...real,
  projectPreview: (path: string) => (fetched.push(path), answer(path)),
  arriving: async (_: string, seen: number) => {
    await after(10);
    return drawnSoFar.slice(seen);
  },
}));

const S = await import("./state");
const arriving = await import("./arriving");

const after = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const part = (path: string, pictured: boolean) => ({ path, source: "s", bundle: true, thumbnail: pictured ? { source: "s", look: 2 } : null });
let stop = () => {};

beforeEach(() => {
  fetched = [];
  S.projects.value = { parts: [part("engine", true), part("knob", true), part("new", false)] } as never;
  S.openPath.value = undefined;
  S.drawnPath.value = undefined;
  S.errorText.value = "";
  arriving.picture.value = undefined;
  arriving.begun.value = false;
  S.viewportRef.current = undefined;
  drawnSoFar = [];
  stop = arriving.watch();
});
afterEach(() => stop());
afterAll(() => {
  S.projects.value = undefined as never;
  S.openPath.value = undefined;
  S.drawnPath.value = undefined;
  S.viewportRef.current = undefined;
  delete page.window;
  delete page.location;
});

test("a part that takes long shows its picture, and loses it once drawn", async () => {
  S.openPath.value = "engine";
  expect(arriving.picture.value).toEqual({ path: "engine" });
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.picture.value).toEqual({ path: "engine", url: "picture of engine" });
  S.drawnPath.value = "engine";
  expect(arriving.waiting.value).toBe(false);
  expect(arriving.picture.value?.url).toBe("picture of engine");
  await after(arriving.FADE_MS + 50);
  expect(arriving.picture.value).toBeUndefined();
});

test("a part drawn at once never shows one", async () => {
  S.openPath.value = "engine";
  await after(100);
  S.drawnPath.value = "engine";
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.picture.value?.url).toBeUndefined();
});

test("another part opened meanwhile shows its own", async () => {
  S.openPath.value = "engine";
  await after(100);
  S.openPath.value = "knob";
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.picture.value).toEqual({ path: "knob", url: "picture of knob" });
});

test("a part without a picture, or whose picture cannot be read, leaves the card to say it is building", async () => {
  S.openPath.value = "new";
  expect(arriving.picture.value).toBeUndefined();
  expect(fetched).toEqual([]);
  expect(arriving.late.value).toBe(false);
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.late.value).toBe(true);
  S.drawnPath.value = "new";
  expect(arriving.late.value).toBe(false);
  answer = async () => null;
  S.openPath.value = "knob";
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.picture.value).toBeUndefined();
  answer = async (path) => `picture of ${path}`;
});

test("a build that fails takes the picture down until one succeeds, whatever the status says next", async () => {
  S.openPath.value = "engine";
  await after(arriving.SHOWN_AFTER_MS + 50);
  S.errorText.value = "the kernel refused";
  await after(arriving.FADE_MS + 50);
  expect(arriving.picture.value).toBeUndefined();
  S.setStatus("saved");
  await after(arriving.SHOWN_AFTER_MS + 50);
  expect(arriving.waiting.value).toBe(false);
  expect(arriving.picture.value).toBeUndefined();
});

test("a part renamed while it is on screen is still drawn", async () => {
  S.openPath.value = "engine";
  S.drawnPath.value = "engine";
  S.snapshot.value = { volume_mm3: 1 } as never;
  S.partMoved("engine", "knob");
  expect(S.openPath.value).toBe("knob");
  expect(arriving.waiting.value).toBe(false);
  expect(S.ownSnapshot.value).toMatchObject({ volume_mm3: 1 });
  S.openPath.value = "new";
  expect(S.ownSnapshot.value).toBeUndefined();
  S.snapshot.value = undefined;
});

/** A body that is one triangle reaching `mm` along X. */
const body = (name: string, mm: number) => ({
  name,
  material: null,
  edges: [],
  positions: new Float32Array([0, 0, 0, mm, 0, 0, 0, 10, 0]),
  normals: new Float32Array(9),
  indices: new Uint32Array([0, 1, 2]),
});

/** A build of the open part that `finish` ends, over a viewport that writes down what it is told. */
function building() {
  const told: string[] = [];
  const viewport = {
    steered: false,
    arrive: (_: unknown, whole: { max: { x: number } }) => told.push(`body to ${whole.max.x}`),
    frameAll: (whole: { max: { x: number } }) => told.push(`framed to ${whole.max.x}`),
    setBackdrop: (on: boolean) => told.push(on ? "backdrop" : "no backdrop"),
  };
  S.viewportRef.current = viewport as never;
  let finish = () => {};
  const whole = new Promise<void>((resolve) => (finish = resolve));
  let left = false;
  const over = arriving.bodiesUntil("a build", whole, () => left, () => void told.push("discarded"));
  return { told, viewport, leave: () => (left = true), end: () => (finish(), over) };
}
const bounds = (x: number) => ({ min: { x: 0, y: 0, z: 0 }, max: { x, y: 10, z: 0 } });

test("bodies land on a picture that says where it was framed, and the camera is put there once", async () => {
  drawnSoFar = [body("nozzle", 40)];
  S.projects.value = { parts: [{ ...part("engine", true), thumbnail: { source: "s", look: 2, framed: [0, 0, 0, 100, 10, 0] } }] } as never;
  S.openPath.value = "engine";
  const build = building();
  await after(arriving.SHOWN_AFTER_MS + 60);
  drawnSoFar = [body("nozzle", 40), body("pump", 100)];
  await after(200);
  await build.end();
  expect(build.told).toEqual(["discarded", "no backdrop", "body to 100", "framed to 100", "body to 100"]);
  expect(arriving.begun.value).toBe(true);
  expect(arriving.framedFor(bounds(100))).toBe(true);
  expect(arriving.framedFor(bounds(120))).toBe(false);
  S.drawnPath.value = "engine";
  expect(arriving.framedFor(bounds(100))).toBe(true);
  await after(20);
  expect(arriving.picture.value).toBeUndefined();
  expect(build.told.at(-1)).toBe("backdrop");
});

test("without such a picture the view follows the bodies, until a hand turns it", async () => {
  drawnSoFar = [body("nozzle", 40)];
  S.openPath.value = "new";
  const build = building();
  await after(arriving.SHOWN_AFTER_MS + 60);
  build.viewport.steered = true;
  drawnSoFar = [body("nozzle", 40), body("pump", 100)];
  await after(200);
  await build.end();
  expect(build.told).toEqual(["discarded", "backdrop", "backdrop", "body to 40", "framed to 40", "body to 100"]);
  expect(arriving.framedFor(bounds(100))).toBe(true);
});

test("a hidden body, a part left, a bed and a cut keep bodies off the screen", async () => {
  drawnSoFar = [body("nozzle", 40)];
  const shows = async (change: (build: ReturnType<typeof building>) => void) => {
    S.openPath.value = "engine";
    const build = building();
    change(build);
    await after(arriving.SHOWN_AFTER_MS + 60);
    await build.end();
    return build.told.filter((said) => said.startsWith("body"));
  };
  expect(await shows(() => {})).toHaveLength(1);
  expect(await shows((build) => build.leave())).toEqual([]);
  S.view.value = "print";
  expect(await shows(() => {})).toEqual([]);
  S.view.value = "model";
  S.sectionAxis.value = "x";
  expect(await shows(() => {})).toEqual([]);
  S.sectionAxis.value = "";
  S.projects.value = { parts: [{ ...part("engine", true), hidden: ["nozzle"] }] } as never;
  expect(await shows(() => {})).toEqual([]);
});
