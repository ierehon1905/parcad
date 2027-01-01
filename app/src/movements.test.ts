import { afterEach, beforeEach, describe, expect, test } from "bun:test";

import type { Mechanism } from "./motion";
import { Movements } from "./movements";

const slide = (label: string, [from, to]: [number, number] = [0, 10], drive: [number, number] = [0, 1]): Mechanism => ({
  label,
  drive,
  moves: [{ body: label, kind: "slide", axis: [0, 0, 1], at: [0, 0, 0], knots: [[drive[0], from], [drive[1], to]] }],
  failsAt: [],
});

/** The frames asked for, run by hand at the times the test gives. */
let frames: ((now: number) => void)[] = [];
const real = globalThis.requestAnimationFrame;
beforeEach(() => {
  frames = [];
  globalThis.requestAnimationFrame = (frame) => frames.push(frame);
});
afterEach(() => void (globalThis.requestAnimationFrame = real));
const runFrame = (now: number) => frames.splice(0).forEach((frame) => frame(now));

describe("a part's movements", () => {
  test("start at the drawn pose, wherever in the range that is", () => {
    const movements = new Movements();
    movements.show([slide("drawer", [0, 40]), slide("latch", [-5, 15])]);
    expect(movements.drives.value).toEqual([0, 0.25]);
  });

  test("one left partway stays there when another is picked", () => {
    const movements = new Movements();
    movements.show([slide("left"), slide("middle"), slide("right")]);
    movements.moveTo(0, 0.5);
    movements.choose(2);
    expect(movements.chosen.value).toBe(2);
    expect(movements.drives.value).toEqual([0.5, 0, 0]);
  });

  test("one only playing goes back to where it was played from when another is picked", () => {
    const movements = new Movements();
    movements.show([slide("left"), slide("right")]);
    movements.moveTo(0, 0.25);
    movements.play(0);
    runFrame(performance.now() + 500);
    expect(movements.drives.value[0]).toBeGreaterThan(0.25);
    movements.choose(1);
    expect(movements.playing.value).toBeUndefined();
    expect(movements.drives.value).toEqual([0.25, 0]);
  });

  test("a press on one playing stops it where it is, and a drag takes it over", () => {
    let plays = 0;
    const movements = new Movements(() => plays++);
    movements.show([slide("left")]);
    movements.play(0);
    runFrame(performance.now() + 1100);
    const reached = movements.drives.value[0];
    movements.play(0);
    runFrame(performance.now() + 1500);
    expect(movements.drives.value[0]).toBe(reached);
    expect(plays).toBe(1);
    movements.play(0);
    movements.moveTo(0, 0.1);
    runFrame(performance.now() + 2000);
    expect(movements.drives.value).toEqual([0.1]);
    expect(movements.playing.value).toBeUndefined();
  });

  test("a sweep turns round at the ends of the drive's own range", () => {
    const movements = new Movements();
    movements.show([slide("press", [0, 4], [0, 4])]);
    const start = performance.now();
    movements.play(0);
    runFrame(start + 10_000);
    expect(movements.drives.value).toEqual([4]);
    runFrame(start + 10_550);
    expect(movements.drives.value[0]).toBeCloseTo(3, 1);
  });
});

describe("the same part built again", () => {
  test("keeps what was moved, by name, and which one has the slider", () => {
    const movements = new Movements();
    movements.show([slide("left"), slide("middle"), slide("right")]);
    movements.choose(2);
    movements.moveTo(2, 0.7);
    movements.show([slide("ring"), slide("left"), slide("right")], true);
    expect(movements.chosen.value).toBe(2);
    expect(movements.drives.value).toEqual([0, 0, 0.7]);
    movements.show([slide("right")], true);
    expect(movements.chosen.value).toBe(0);
    expect(movements.drives.value).toEqual([0.7]);
  });

  test("leaves one as drawn where it is drawn now, not at the old value", () => {
    const movements = new Movements();
    movements.show([slide("latch", [-5, 15])]);
    movements.show([slide("latch", [-10, 10])], true);
    expect(movements.drives.value).toEqual([0.5]);
  });

  test("puts one whose drive has changed back as drawn", () => {
    const movements = new Movements();
    movements.show([slide("press", [0, 4], [0, 4])]);
    movements.moveTo(0, 3);
    movements.show([slide("press", [0, 2], [0, 2])], true);
    expect(movements.drives.value).toEqual([0]);
  });

  test("goes on playing, wherever in the list it now is", () => {
    const movements = new Movements();
    movements.show([slide("left"), slide("right")]);
    movements.play(1);
    movements.show([slide("right")], true);
    expect(movements.playing.value).toBe(0);
    runFrame(performance.now() + 500);
    expect(movements.drives.value[0]).toBeGreaterThan(0);
    movements.show([slide("left")], true);
    expect(movements.playing.value).toBeUndefined();
  });

  test("another part starts afresh", () => {
    const movements = new Movements();
    movements.show([slide("left"), slide("right")]);
    movements.choose(1);
    movements.moveTo(1, 0.4);
    movements.show([slide("left"), slide("right")]);
    expect(movements.chosen.value).toBe(0);
    expect(movements.drives.value).toEqual([0, 0]);
  });
});

test("playing another puts back the one that was only playing", () => {
  const movements = new Movements();
  movements.show([slide("drawer"), slide("lid")]);
  movements.play(0);
  runFrame(performance.now() + 500);
  expect(movements.drives.value[0]).toBeGreaterThan(0);
  movements.play(1);
  expect(movements.playing.value).toBe(1);
  expect(movements.drives.value).toEqual([0, 0]);
});

test("every moving body is posed, and one no longer asked about is left to whoever stands it", () => {
  const movements = new Movements();
  movements.show([slide("drawer", [0, 40]), slide("latch")]);
  movements.moveTo(0, 0.5);
  const posed = new Map<string, number[] | undefined>();
  movements.pose({ setBodyPose: (name, pose) => void posed.set(name, pose) });
  expect([...posed.keys()]).toEqual(["drawer", "latch"]);
  expect(posed.get("drawer")![11]).toBe(20);
});
