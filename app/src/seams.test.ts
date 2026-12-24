import { describe, expect, test } from "bun:test";
import { box, build, cylinder } from "./dsl";
import ready from "../../eval/seams.json";

const rail = () => box(300, 40, 6).at(0, 0, 3);
const seams = (part: ReturnType<typeof build>) => part.nodes.filter((n) => n.op === "split_at").map((n) => n.seam);

describe("a cut along a seam", () => {
  test("both sides carry one seam, and the graph says a host must read it", () => {
    const [left, right] = rail().splitAt(0, { up: "x", seam: "puzzle" });
    const doc = build({ left, right });
    expect(seams(doc)).toEqual([ready.puzzle, ready.puzzle]);
    expect(doc.requires?.map((r) => r.feature)).toContain("split-seam");
  });

  test("a named seam is a line like any other, the one the core's tests read", () => {
    for (const [name, seam] of Object.entries(ready)) {
      const [left] = rail().splitAt(0, { up: "x", seam: name as "puzzle" });
      expect(seams(build({ left }))).toEqual([seam]);
    }
    expect(() => rail().splitAt(0, { up: "x", seam: "toString" as "puzzle" })).toThrow('seam is "puzzle"');
  });

  test("a cut with no seam reads as it always did", () => {
    const [left, right] = rail().splitAt(0, { up: "x" });
    const doc = build({ left, right });
    expect(seams(doc)).toEqual([undefined, undefined]);
    expect(doc.requires?.map((r) => r.feature)).not.toContain("split-seam");
  });

  test("the walls run the way the part prints", () => {
    const [left] = box(6, 300, 40).printedUp("x").splitAt(0, { up: "y", seam: [[0, -5], [6, -8], [6, 8], [0, 5]], gap: 0.1 });
    expect(seams(build({ left }))).toEqual([{ line: [[0, -5], [6, -8], [6, 8], [0, 5]], gap: 0.1, depth: { x: 1, y: 0, z: 0 } }]);
  });

  test("what is not a seam is refused with one that is", () => {
    expect(() => rail().splitAt(0, { up: "x", seam: "jigsaw" as "puzzle" })).toThrow('seam is "puzzle", "dovetail", or your own line');
    expect(() => rail().splitAt(0, { up: "x", gap: 0.2 })).toThrow("gap is the room left along a seam");
    expect(() => rail().splitAt(0, { up: "x", seam: "puzzle", gap: -1 })).toThrow("usually 0.2");
    expect(() => rail().splitAt(0, { up: "x", joint: "puzzle" } as object)).toThrow('no option "joint"; it takes up, seam and gap');
    expect(() => rail().splitAt(0, { up: "x", seam: [[0, -5], cylinder(1, 1)] as unknown as [] })).toThrow("splitAt's seam entry 1");
  });
});
