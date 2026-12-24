import { expect, test } from "bun:test";
import * as THREE from "three";

import { band } from "./mark-band";
import type { Point3, Screen } from "./mark-geometry";
import { SeenPart, type SeenBody, type SeenFrom } from "./mark-view";

const SIZE = 800;

/** A mesh as one body, looked at from `eye`. */
function seenFrom(eye: Point3, solids: Record<string, THREE.BufferGeometry>, cuts: SeenFrom["cuts"] = []): SeenFrom {
  const camera = new THREE.PerspectiveCamera(38, 1, 0.1, 1000);
  camera.up.set(0, 0, 1);
  camera.position.set(...eye);
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld();
  const toClip = new THREE.Matrix4().multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse).toArray();
  const bodies = Object.entries(solids).map(([body, solid]): SeenBody => {
    const index = solid.getIndex()!.array;
    return { body, positions: solid.getAttribute("position").array, index, start: 0, count: index.length / 3, toClip, toScene: new THREE.Matrix4().toArray() };
  });
  return { bodies, left: 0, top: 0, width: SIZE, height: SIZE, mmPerPixelPerDepth: (2 * Math.tan((19 * Math.PI) / 180)) / SIZE, cuts, faceOf: () => undefined };
}

function box(size: Point3, at: Point3 = [0, 0, 0]) {
  return new THREE.BoxGeometry(...size).translate(...at);
}

function onScreen({ bodies: [first] }: SeenFrom, p: Point3): Screen {
  const v = new THREE.Vector3(...p).applyMatrix4(new THREE.Matrix4().fromArray(first!.toClip));
  return [((v.x + 1) / 2) * SIZE, ((1 - v.y) / 2) * SIZE];
}

function* triangles(flat: readonly number[]): Generator<[Point3, Point3, Point3]> {
  for (let i = 0; i < flat.length; i += 9) yield [0, 3, 6].map((k) => flat.slice(i + k, i + k + 3)) as [Point3, Point3, Point3];
}

const screenArea = ([a, b, c]: Screen[]) => Math.abs((b![0] - a![0]) * (c![1] - a![1]) - (b![1] - a![1]) * (c![0] - a![0])) / 2;
const areaOf = (flat: readonly number[]) => [...triangles(flat)].reduce((sum, t) => sum + new THREE.Triangle(...(t.map((p) => new THREE.Vector3(...p)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3])).getArea(), 0);

/** A round loop on screen, as the wedges that fill it, and its area. */
function disc([x, y]: Screen, radius: number, sides = 48) {
  const rim = Array.from({ length: sides }, (_, i): Screen => [x + radius * Math.cos((i / sides) * 2 * Math.PI), y + radius * Math.sin((i / sides) * 2 * Math.PI)]);
  const fill = rim.map((p, i): [Screen, Screen, Screen] => [[x, y], p, rim[(i + 1) % sides]!]);
  return { rim, fill, area: fill.reduce((sum, wedge) => sum + screenArea(wedge), 0) };
}

const covered = (from: SeenFrom, inside: Map<string, number[]>) =>
  [...inside.values()].reduce((sum, flat) => sum + [...triangles(flat)].reduce((s, t) => s + screenArea(t.map((p) => onScreen(from, p))), 0), 0);

test("a loop over a box's corner covers all of it, in the box's own faces", () => {
  const from = seenFrom([60, -80, 70], { box: box([40, 40, 40]) });
  const { rim, fill, area } = disc(onScreen(from, [20, -20, 20]), 90);
  const inside = new SeenPart(from, rim).inside(fill);
  expect(covered(from, inside)).toBeCloseTo(area, 3);
  for (const triangle of triangles(inside.get("box")!)) {
    // Every corner of a piece lies in one and the same face: a piece across an edge would sink under it.
    const faces = [0, 1, 2].filter((k) => triangle.every((p) => Math.abs(Math.abs(p[k]!) - 20) < 1e-9));
    expect(faces.length).toBeGreaterThan(0);
  }
});

test("what stands in front takes its own share of a loop, and what it hides is left out", () => {
  const from = seenFrom([30, -90, 60], { plate: box([400, 400, 4], [0, 0, -2]), peg: new THREE.CylinderGeometry(6, 6, 30, 40).rotateX(Math.PI / 2).translate(0, 0, 15) });
  const { rim, fill, area } = disc(onScreen(from, [0, 0, 15]), 130);
  const inside = new SeenPart(from, rim).inside(fill);
  // Neither a gap between the two nor a place covered twice.
  expect(covered(from, inside)).toBeCloseTo(area, 2);
  // Behind the peg, seen from the eye.
  const behind: Point3 = [-3, 9, 0];
  const on = (flat: readonly number[]) => [...triangles(flat)].some(([a, b, c]) => a[2] > -1e-6 && new THREE.Triangle(new THREE.Vector3(...a), new THREE.Vector3(...b), new THREE.Vector3(...c)).containsPoint(new THREE.Vector3(...behind)));
  expect(new SeenPart(from, rim).at(onScreen(from, behind))?.body).toBe("peg");
  expect(on(inside.get("plate")!)).toBe(false);
});

test("a line goes on over an edge and over a seam between two bodies, and breaks where the surface behind is farther", () => {
  const flush = seenFrom([60, -80, 70], { tray: box([40, 40, 30], [0, 0, -5]), lid: box([40, 40, 10], [0, 0, 15]) });
  const over = [onScreen(flush, [0, 0, 20]), onScreen(flush, [0, -20, 15]), onScreen(flush, [0, -20, 0])];
  const [run, ...more] = new SeenPart(flush, over).trail(over);
  expect(more).toEqual([]);
  expect(run!.map((spot) => spot.body)).toContain("tray");
  expect(run!.map((spot) => spot.body)).toContain("lid");

  const stepped = seenFrom([30, -90, 60], { plate: box([120, 120, 4], [0, 0, -2]), block: box([20, 20, 10], [0, 0, 5]) });
  const past = [onScreen(stepped, [0, 0, 10]), onScreen(stepped, [0, 55, 0])];
  expect(new SeenPart(stepped, past).trail(past).map((r) => r[0]!.body)).toEqual(["block", "plate"]);
});

test("a section's cut face hides what is behind it and is not drawn on", () => {
  const cutOpen = seenFrom([0, -90, 40], { block: box([40, 40, 40]) }, [[0, 1, 0, 0]]);
  const onCut = onScreen(cutOpen, [0, 0, 0]);
  const onTop = onScreen(cutOpen, [0, 10, 20]);
  const part = new SeenPart(cutOpen, [onCut, onTop]);
  expect(part.at(onCut)).toBeUndefined();
  expect(part.at(onTop)!.point[2]).toBeCloseTo(20, 6);
  expect([...part.inside(disc(onCut, 20).fill).values()].flat()).toEqual([]);
});

/** The line drawn from one point of the part to the next, as wide as asked. */
function drawn(from: SeenFrom, points: Point3[], widthMm: number) {
  const path = points.map((p) => onScreen(from, p));
  const seen = new SeenPart(from, [...path, [0, 0], [SIZE, SIZE]]);
  const runs = seen.trail(path);
  const all = runs.flat();
  return band(seen, runs, widthMm / all[Math.floor(all.length / 2)]!.mmPerPixel);
}

test("a line keeps its width on the surface, with round ends, and turns over an edge without a gap", () => {
  const from = seenFrom([60, -80, 70], { box: box([40, 40, 40]) });
  const flat = drawn(from, [[-10, 0, 20], [10, 0, 20]], 2).get("box")!;
  expect(areaOf(flat) / (20 * 2 + Math.PI)).toBeCloseTo(1, 2);

  const over = drawn(from, [[0, 0, 20], [0, -20, 20], [0, -20, 0]], 2).get("box")!;
  expect(areaOf(over) / (40 * 2 + Math.PI)).toBeCloseTo(1, 2);
  // Its two halves meet along the edge itself, the line's whole width of it.
  const onEdge = [...triangles(over)].flat().filter((p) => Math.abs(p[1] + 20) < 1e-9 && Math.abs(p[2] - 20) < 1e-9);
  expect(Math.max(...onEdge.map((p) => p[0])) - Math.min(...onEdge.map((p) => p[0]))).toBeCloseTo(2, 1);
});

test("a stroke that doubles back covers a place once", () => {
  const from = seenFrom([60, -80, 70], { box: box([40, 40, 40]) });
  const flat = drawn(from, [[-10, 0, 20], [10, 0, 20], [-10, 0, 20]], 4).get("box")!;
  expect(areaOf(flat) / (20 * 4 + Math.PI * 4)).toBeCloseTo(1, 2);
});

test("a line beside a seam spreads onto the next body, and not onto the faces the two meet in", () => {
  const from = seenFrom([60, -80, 70], { left: box([20, 40, 10], [-10, 0, 0]), right: box([20, 40, 10], [10, 0, 0]) });
  const beside = drawn(from, [[-1, -10, 5], [-1, 10, 5]], 6);
  expect([...beside.keys()].sort()).toEqual(["left", "right"]);
  for (const flat of beside.values()) for (const p of [...triangles(flat)].flat()) expect(p[2]).toBeCloseTo(5, 4);
});
