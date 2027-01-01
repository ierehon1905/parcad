import { describe, expect, test } from "bun:test";

import { suggestFaceSelector } from "./face-selector";
import type { FaceSummary } from "./state";

function plane(
  centroid: [number, number, number],
  direction: [number, number, number],
  extra: Partial<FaceSummary> = {},
): FaceSummary {
  return {
    area_mm2: 100,
    centroid,
    adjacent: [],
    surface: { kind: "plane", direction },
    ...extra,
  };
}

function cylinder(
  centroid: [number, number, number],
  direction: [number, number, number],
  extra: Partial<FaceSummary> = {},
): FaceSummary {
  return {
    area_mm2: 50,
    centroid,
    adjacent: [],
    surface: { kind: "cylinder", direction, radius: 3 },
    ...extra,
  };
}

const boxFaces: FaceSummary[] = [
  plane([0, 0, 10], [0, 0, 1]),
  plane([0, 0, -10], [0, 0, -1]),
  plane([10, 0, 0], [1, 0, 0]),
  plane([-10, 0, 0], [-1, 0, 0]),
  plane([0, 10, 0], [0, 1, 0]),
  plane([0, -10, 0], [0, -1, 0]),
];

describe("suggestFaceSelector", () => {
  test("names each face of a plain box by facing alone", () => {
    expect(suggestFaceSelector(boxFaces[0]!, boxFaces)).toBe('{ facing: "+z" }');
    expect(suggestFaceSelector(boxFaces[3]!, boxFaces)).toBe('{ facing: "-x" }');
  });

  test("adds local `at` when two planar faces share a normal", () => {
    const stepTop = plane([5, 0, 10], [0, 0, 1]);
    const stepLow = plane([-5, 0, 5], [0, 0, 1]);
    const faces = [...boxFaces.slice(1), stepTop, stepLow];

    expect(suggestFaceSelector(stepTop, faces)).toBe('{ facing: "+z", at: { z: "max" } }');
    expect(suggestFaceSelector(stepLow, faces)).toBe('{ facing: "+z", at: { z: "min" } }');
  });

  test("uses `on` to name a tagged pocket floor inside a box", () => {
    const floor = plane([0, 0, 4], [0, 0, 1], { tags: ["pocket"] });
    const pocketWall = plane([5, 0, 7], [-1, 0, 0], { tags: ["pocket"] });
    const top = plane([0, 0, 10], [0, 0, 1], { tags: ["body"] });
    const middleStep = plane([0, 0, 2], [0, 0, 1], { tags: ["body"] });
    const faces = [...boxFaces.slice(1), top, middleStep, floor, pocketWall];

    expect(suggestFaceSelector(floor, faces)).toBe('{ on: "pocket", facing: "+z" }');
  });

  test("names a lone cylindrical bore by surface, and disambiguates two bores by axis or position", () => {
    const boreA = cylinder([-10, 0, 0], [0, 0, 1]);
    expect(suggestFaceSelector(boreA, [...boxFaces, boreA])).toBe('{ parallel: "z" }');

    const boreB = cylinder([10, 0, 0], [0, 0, 1]);
    expect(suggestFaceSelector(boreB, [...boxFaces, boreA, boreB])).toBe(
      '{ parallel: "z", at: { x: "max" } }',
    );

    const sideBore = cylinder([0, 0, 0], [1, 0, 0]);
    expect(suggestFaceSelector(sideBore, [...boxFaces, boreA, sideBore])).toBe('{ parallel: "x" }');
  });

  test("maps nurbs to bspline and stays conservative about flat bsplines", () => {
    const nurbs: FaceSummary = {
      area_mm2: 80,
      centroid: [0, 0, 5],
      adjacent: [],
      surface: { kind: "nurbs" },
    };
    const faces = [...boxFaces, nurbs];
    expect(suggestFaceSelector(nurbs, faces)).toBe('{ surface: "bspline" }');
    // Because a flat B-spline could also face +z in the kernel, a plane beside one pairs `surface: "plane"`.
    expect(suggestFaceSelector(boxFaces[0]!, faces)).toBe('{ surface: "plane", facing: "+z" }');
  });

  test("scopes candidates to the face's own body in multi-body parts", () => {
    const baseTop = plane([0, 0, 10], [0, 0, 1], { body: "base" });
    const lidTop = plane([0, 0, 20], [0, 0, 1], { body: "lid" });
    const all = [
      ...boxFaces.slice(1).map((f) => ({ ...f, body: "base" })),
      baseTop,
      ...boxFaces.slice(1).map((f) => ({ ...f, body: "lid" })),
      lidTop,
    ];
    expect(suggestFaceSelector(baseTop, all)).toBe('{ facing: "+z" }');
    expect(suggestFaceSelector(lidTop, all)).toBe('{ facing: "+z" }');
  });

  test("refuses when no exact selector uniquely identifies the face", () => {
    const low = plane([0, 0, 0], [0, 0, 1]);
    const mid = plane([0, 0, 5], [0, 0, 1]);
    const high = plane([0, 0, 10], [0, 0, 1]);
    expect(suggestFaceSelector(mid, [low, mid, high])).toBeUndefined();
  });

  test("does not call a face an extreme the kernel would not", () => {
    const top = plane([0, 0, 10], [0, 0, 1]);
    const justBelow = plane([5, 0, 10 - 5e-5], [0, 0, 1]);
    const underIt = plane([5, 0, 0], [0, 0, 1]);
    expect(suggestFaceSelector(justBelow, [top, justBelow, underIt])).toBeUndefined();
  });

  test("does not invent a cardinal facing for a tilted plane", () => {
    const tilted = plane([0, 0, 5], [0, Math.SQRT1_2, Math.SQRT1_2]);
    const tilted2 = plane([0, 0, 0], [0, Math.SQRT1_2, Math.SQRT1_2]);
    expect(suggestFaceSelector(tilted, [tilted, tilted2])).toBe('{ at: { z: "max" } }');
  });
});
