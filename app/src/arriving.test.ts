import { afterEach, beforeEach, expect, mock, test } from "bun:test";

let fetched: string[] = [];
let answer: (path: string) => Promise<string | null> = async (path) => `picture of ${path}`;
const real = await import("./backend");
mock.module("./backend", () => ({ ...real, projectPreview: (path: string) => (fetched.push(path), answer(path)) }));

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
  stop = arriving.watch();
});
afterEach(() => stop());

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
