import { describe, expect, test } from "bun:test";
import { build, extrude, frame } from "./dsl";

describe("the plane an outline is drawn on", () => {
  const slice: [number, number][] = [[0, 0], [50, 0], [0, 40]];

  test("a named plane is the frame facing that way", () => {
    const drawn = (on: "XZ" | "YZ") => build(extrude(slice, 6, { on }));
    expect(drawn("XZ")).toEqual(build(extrude(slice, 6).in(frame().facing("front"))));
    expect(drawn("YZ")).toEqual(build(extrude(slice, 6).in(frame().facing("right"))));
    expect(build(extrude(slice, 6, { on: "XY" }))).toEqual(build(extrude(slice, 6).in(frame())));
  });

  test("a side, a turned name and a stray option are answered with the plane they mean", () => {
    const on = (value: unknown) => () => extrude(slice, 6, { on: value } as never);
    expect(on("front")).toThrow('Write { on: "XZ" }');
    expect(on("left")).toThrow('Write { on: "YZ" }');
    expect(on("zx")).toThrow('Write { on: "XZ" }');
    expect(on([1, 0, 0])).toThrow("got [1,0,0]");
    expect(() => extrude(slice, 6, { plane: "XZ" } as never)).toThrow('no key "plane" (write on: "XZ" instead)');
    expect(() => extrude(slice, 6, { axis: "x" } as never)).toThrow('no key "axis" (write on: "YZ" instead)');
    expect(() => extrude(slice, 6, { view: "front" } as never)).toThrow('(write on: "XZ" instead)');
    expect(() => extrude(slice, 6, { direction: "-Y" } as never)).toThrow('(write on: "XZ" instead)');
    expect(() => extrude(slice, 6, { along: "length" } as never)).toThrow('no key "along" (write on instead)');
    expect(() => extrude(slice, 6, { depth: 3 } as never)).toThrow('no key "depth"');
  });

  test("points named by their axes are given back as pairs on that plane", () => {
    const named = (outline: unknown) => () => extrude(outline as never, 6);
    expect(named([{ y: 0, z: 0 }, { z: 0, y: 50 }, { y: 0, z: 40 }])).toThrow('Write [[0,0],[50,0],[0,40]] with { on: "YZ" }');
    expect(named([{ x: 0, z: 0 }, { x: 50, z: 0 }, { x: 0, z: 40 }])).toThrow('with { on: "XZ" }');
    expect(named([{ x: 0, y: 0 }, { x: 50, y: 0 }, { x: 0, y: 40 }])).toThrow("Write [[0,0],[50,0],[0,40]].");
    expect(named([{ y: 0, z: 0 }, [5, 0], { through: { y: 3, z: 3 } }])).toThrow('Write [[0,0],[5,0],{"through":[3,3]}] with');
    expect(named([[0, 0], [5, 0], { at: { y: 3, z: 3 }, round: 1 }])).toThrow('{"at":[3,3],"round":1}] with { on: "YZ" }');
    expect(named([{ y: 0, z: 0 }, { curve: (t: number) => [t, t], from: 0, to: 1, tolerance: 0.01 }])).toThrow('Write each point as [y, z] with { on: "YZ" }');
    expect(named({ outer: slice, holes: [[{ y: 2, z: 2 }, { y: 6, z: 2 }, { y: 2, z: 6 }]] })).toThrow('with { on: "YZ" }');
  });

  test("a plane already given is kept when the points are given back", () => {
    const corner = [{ y: 0, z: 0 }, { y: 5, z: 0 }, { y: 0, z: 5 }] as never;
    expect(() => extrude(corner, 6, { on: "YZ" })).toThrow("Write [[0,0],[5,0],[0,5]].");
    expect(() => extrude(corner, 6, { on: "XZ" })).toThrow('with { on: "YZ" }');
    expect(() => extrude(corner, 6, { on: frame(5, 0, 0).facing("right") })).toThrow("Write [[0,0],[5,0],[0,5]], in the frame's own x and y.");
  });
});
