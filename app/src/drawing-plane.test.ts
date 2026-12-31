import { describe, expect, test } from "bun:test";
import { __parcadTakeNotes, box, build, extrude, frame, ngon, surfaceExtrude, svgPath, text } from "./dsl";

describe("the plane an outline is drawn on", () => {
  const slice: [number, number][] = [[0, 0], [50, 0], [0, 40]];

  test("a named plane is the frame facing that way", () => {
    const drawn = (on: "XZ" | "YZ") => build(extrude(slice, 6, { on }));
    expect(drawn("XZ")).toEqual(build(extrude(slice, 6).in(frame().facing("front"))));
    expect(drawn("YZ")).toEqual(build(extrude(slice, 6).in(frame().facing("right"))));
    expect(build(extrude(slice, 6, { on: "XY" }))).toEqual(build(extrude(slice, 6).in(frame())));
  });

  test("everything drawn on a plane takes the same planes", () => {
    const lid = box(40, 30, 4).face("top");
    const makers = [
      (on?: unknown) => ngon(6, 20, 10, { on } as never),
      (on?: unknown) => surfaceExtrude(slice, 6, { on } as never),
      (on?: unknown) => text("A", 6, 1, { on } as never),
      (on?: unknown) => svgPath("M0 0H9V9H0Z", 2, { on } as never),
    ];
    for (const made of makers) {
      expect(build(made("XZ"))).toEqual(build(made().in(frame().facing("front"))));
      expect(build(made("YZ"))).toEqual(build(made().in(frame().facing("right"))));
      expect(build(made(lid))).toEqual(build(made().in(lid)));
      expect(() => made("front")).toThrow('"XZ"');
    }
  });

  test("a side and a turned name are answered with the plane they mean", () => {
    const on = (value: unknown) => () => extrude(slice, 6, { on: value } as never);
    expect(on("front")).toThrow('Write { on: "XZ" }');
    expect(on("left")).toThrow('Write { on: "YZ" }');
    expect(on("zx")).toThrow('Write { on: "XZ" }');
    expect(on([1, 0, 0])).toThrow("got [1,0,0]");
  });

  test("a stray option builds as it always did, and the notes give the one it meant", () => {
    const noted = (options: object) => {
      __parcadTakeNotes();
      expect(build(extrude(slice, 6, options as never))).toEqual(build(extrude(slice, 6)));
      return __parcadTakeNotes().values.map(({ label, value }) => `${label}: ${value}`);
    };
    const [said] = noted({ plane: "XZ" });
    expect(said).toBe('ignored, and may be refused later: extrude\'s options object has no key "plane" (write on: "XZ" instead); its keys are `on` and `draft`.');
    expect(noted({ axis: "x" })[0]).toContain('no key "axis" (write on: "YZ" instead)');
    expect(noted({ view: "front" })[0]).toContain('(write on: "XZ" instead)');
    expect(noted({ direction: "-Y" })[0]).toContain('(write on: "XZ" instead)');
    expect(noted({ along: "length" })[0]).toContain('no key "along" (write on instead)');
    expect(noted({ depth: 3 })[0]).toContain('no key "depth"');
    expect(noted({ draft: 0 })).toEqual([]);
  });

  test("the same stray option is noted once however many shapes carry it", () => {
    __parcadTakeNotes();
    for (let i = 0; i < 5; i += 1) ngon(6, 20 + i, 10, { plane: "XZ" } as never);
    expect(__parcadTakeNotes().values.length).toBe(1);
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
