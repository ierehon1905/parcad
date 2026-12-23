import { expect, test } from "bun:test";
import * as THREE from "three";

import { jumped, loopOf, loopTriangles, patches, resample, strip, trailRuns, type Screen, type Spot } from "./mark-geometry";
import { describe } from "./mark-words";

const triangulate = (outline: Screen[]) =>
  THREE.ShapeUtils.triangulateShape(outline.map(([x, y]) => new THREE.Vector2(x, y)), []) as [number, number, number][];

/** A plate at z = 0 seen from straight above, one millimetre to a pixel: the surface under a screen point. */
function plate(body = "plate"): (at: Screen) => Spot {
  return ([x, y]) => ({ point: [x, y, 0], normal: [0, 0, 1], face: 1, body, mmPerPixel: 1 });
}

function circle(radius: number, steps = 64): Screen[] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const a = (i / steps) * Math.PI * 2;
    return [radius * Math.cos(a), radius * Math.sin(a)] as Screen;
  });
}

test("a stroke is laid at even spacing, ending where the hand stopped", () => {
  const laid = resample([[0, 0], [10, 0], [10, 7]], 3);
  for (let i = 1; i < laid.length - 1; i++) expect(Math.hypot(laid[i]![0] - laid[i - 1]![0], laid[i]![1] - laid[i - 1]![1])).toBeLessThanOrEqual(3 + 1e-9);
  expect(laid[laid.length - 1]).toEqual([10, 7]);
});

/** An arc of a circle through `degrees`, starting at angle 0. */
function arc(radius: number, degrees: number, steps = 80): Screen[] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const a = ((i / steps) * degrees * Math.PI) / 180;
    return [radius * Math.cos(a), radius * Math.sin(a)] as Screen;
  });
}

test("a closed stroke is a loop, and so is a horseshoe left open at the end", () => {
  expect(loopOf(circle(40))).toBeDefined();
  expect(loopOf(arc(40, 290))).toBeDefined();
  // Turned past half way and still wide open: an arc drawn along something, not round it.
  expect(loopOf(arc(40, 200))).toBeUndefined();
});

test("a stroke that runs past its start is closed where it crosses, the overshoot let go", () => {
  const overshoot = arc(40, 400);
  const loop = loopOf(overshoot)!;
  expect(loop).toBeDefined();
  // Closed at the crossing near the start: it goes round once, not once and a bit.
  expect(loop.length).toBeLessThan(resample(overshoot, 6).length);
  const first = loop[0]!;
  expect(Math.hypot(first[0] - 40, first[1])).toBeLessThan(8);
});

test("a straight line, a wave and a short scribble are lines across the part", () => {
  expect(loopOf([[0, 0], [300, 0]])).toBeUndefined();
  const wave = Array.from({ length: 100 }, (_, i) => [i * 4, 25 * Math.sin(i / 6)] as Screen);
  expect(loopOf(wave)).toBeUndefined();
  expect(loopOf(circle(10))).toBeUndefined();
});

test("a long line with a small curl in it is still a line", () => {
  const curl = arc(12, 380, 30).map(([x, y]) => [150 + y, 12 - x] as Screen);
  expect(loopOf([[0, 0], [100, 0], ...curl, [200, 0], [400, 0]])).toBeUndefined();
});

test("a painted hairpin keeps its width through the turn", () => {
  const at = plate();
  const hairpin = [...[0, 5, 10, 15].map((x) => at([x, 0])), ...[15, 10, 5, 0].map((x) => at([x, 4]))];
  const { positions } = strip(hairpin, 2);
  for (let i = 0; i < positions.length; i += 6) {
    const width = Math.hypot(positions[i]! - positions[i + 3]!, positions[i + 1]! - positions[i + 4]!);
    expect(width).toBeCloseTo(2, 6);
  }
});

test("a loop's patch covers its inside and nothing past its line", () => {
  const radius = 40;
  const inside = loopTriangles(circle(radius), 5, triangulate);
  let area = 0;
  for (const [a, b, c] of inside) {
    area += Math.abs((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2;
    for (const [x, y] of [a, b, c]) expect(Math.hypot(x, y)).toBeLessThanOrEqual(radius + 1e-9);
    const sides = [Math.hypot(a[0] - b[0], a[1] - b[1]), Math.hypot(b[0] - c[0], b[1] - c[1]), Math.hypot(c[0] - a[0], c[1] - a[1])];
    expect(Math.max(...sides)).toBeLessThanOrEqual(5 * 1.5 + 1e-9);
  }
  // The outline is a polygon inside the circle: within a percent of it at this spacing.
  expect(area / (Math.PI * radius * radius)).toBeGreaterThan(0.99);
});

test("a loop that crosses onto another body is cut into a patch on each", () => {
  const onTwo = ([x, y]: Screen): Spot => ({ point: [x, y, 0], normal: [0, 0, 1], body: x < 0 ? "lid" : "tray", mmPerPixel: 1 });
  const byBody = patches(loopTriangles(circle(30), 5, triangulate), onTwo);
  expect([...byBody.keys()].sort()).toEqual(["lid", "tray"]);
});

test("neighbours far apart on the part sit across an edge; a surface seen at a slant is not one", () => {
  const near: Spot = { point: [0, 0, 0], normal: [0, 0, 1], body: "b", mmPerPixel: 0.1 };
  const slanted: Spot = { ...near, point: [0, 0, 2] };
  const behind: Spot = { ...near, point: [0, 0, 30] };
  expect(jumped(near, slanted, 3)).toBe(false);
  expect(jumped(near, behind, 3)).toBe(true);
  expect(jumped(near, { ...near, body: "other" }, 3)).toBe(true);
});

test("a line breaks where it leaves the part or jumps an edge, and keeps every run that has length", () => {
  const at = plate();
  const behind = (s: Screen): Spot => ({ ...at(s), point: [s[0], s[1], 50] });
  const trail = [at([0, 0]), at([3, 0]), undefined, at([9, 0]), at([12, 0]), behind([15, 0]), behind([18, 0])];
  expect(trailRuns(trail, 3).map((run) => run.length)).toEqual([2, 2, 2]);
});

test("a strip keeps its width in millimetres along a line on the surface", () => {
  const at = plate();
  const { positions } = strip([at([0, 0]), at([10, 0]), at([20, 5])], 2);
  for (let i = 0; i < positions.length; i += 6) {
    const width = Math.hypot(positions[i]! - positions[i + 3]!, positions[i + 1]! - positions[i + 4]!, positions[i + 2]! - positions[i + 5]!);
    expect(width).toBeCloseTo(2, 9);
    expect(positions[i + 2]).toBe(0);
  }
});

test("the model is told each mark by number, with the ids list_entities gives", () => {
  const spot: Spot = { point: [-8.4, 13.3, 18], normal: [0, 0, 1], face: 67, body: "lid", mmPerPixel: 0.1 };
  const faces = [];
  faces[67] = { surface: { kind: "plane", direction: [0, 0, 1] }, area_mm2: 2290.3, centroid: [0, 0, 18], body: "lid" };
  const told = describe(
    [
      { kind: "pin", spot },
      { kind: "area", circled: true, covers: [spot, { ...spot, point: [-2, 9, 18] }], along: [[-8, 13, 18], [-2, 9, 18], [-5, 8, 18]] },
    ],
    faces as never,
    "board-case",
  );
  expect(told).toContain("2 spots on 'board-case'");
  expect(told).toContain("1. a pin at (-8.4, 13.3, 18.0) mm on face@67 (a plane facing +z, 2290.3 mm²");
  expect(told).toContain("2. a region circled on the surface, spanning 6.4 × 4.3 × 0 mm");
  expect(told).toContain("100 % on face@67");
  expect(told).toContain("its outline through (-8.0, 13.0, 18.0)");
});
