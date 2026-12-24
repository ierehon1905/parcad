import { beforeEach, describe, expect, test } from "bun:test";
import { box, brief, build, cylinder, dropIn } from "./dsl";
import { runState } from "./dsl/state";
import ready from "../../eval/seams.json";

const rail = () => box(300, 40, 6).at(0, 0, 3);
const seams = (part: ReturnType<typeof build>) => part.nodes.filter((n) => n.op === "split_at").map((n) => n.seam);

beforeEach(() => {
  runState.jointGapMm = undefined;
  runState.cutsMarked = 0;
});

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

  test("a brief says what gap the user's printer needs, wherever it stands, and a joint may say its own", () => {
    const [left] = rail().splitAt(0, { up: "x", seam: "puzzle" });
    const [own] = rail().splitAt(0, { up: "x", seam: "puzzle", gap: 0.3 });
    brief({ jointGapMm: 0.12, printer: { bed: [300, 300, 280] } });
    const doc = build({ left, own });
    expect(seams(doc).map((seam) => (seam as { gap: number }).gap)).toEqual([0.12, 0.3]);
    expect(doc.brief).toEqual({ printer: { bed: [300, 300, 280] } });
    expect(doc.requires?.map((r) => r.feature)).toContain("printer-bed");
    expect(() => brief({ jointGapMm: 2 })).toThrow("0 to 1; got 2");
  });

  test("a printer is a name or a size", () => {
    expect(() => brief({ printer: { bed: [300, 300] } as never })).toThrow("bed the largest [x, y, z]");
    expect(() => brief({ printer: { name: "Voron", size: [300, 300, 280] } as never })).toThrow("bed: [300, 300, 280]");
    expect(() => brief({ printer: 256 as never })).toThrow('its name, "Bambu P1S"');
  });

  test("what is not a seam is refused with one that is", () => {
    expect(() => rail().splitAt(0, { up: "x", seam: "jigsaw" as "puzzle" })).toThrow('seam is "puzzle", "dovetail", or your own line');
    expect(() => rail().splitAt(0, { up: "x", gap: 0.2 })).toThrow("gap is the room left along a seam");
    expect(() => rail().splitAt(0, { up: "x", seam: "puzzle", gap: -1 })).toThrow("usually 0.2");
    expect(() => rail().splitAt(0, { up: "x", joint: "puzzle" } as object)).toThrow('no option "joint"; it takes up, seam, gap, pins and mark');
    expect(() => rail().splitAt(0, { up: "x", seam: [[0, -5], cylinder(1, 1)] as unknown as [] })).toThrow("splitAt's seam entry 1");
  });
});

describe("a cut kept in line by loose pins", () => {
  test("each pin is a body that lies down to print, and every side asks for the same pins", () => {
    const [lower, upper, pinA, pinB, ...more] = box(60, 60, 80).splitAt(0, { pins: 2 });
    expect(more).toEqual([]);
    const doc = build({ lower, upper, pinA: pinA!, pinB: pinB! });
    const pins = { count: 2, gap: 0.2, lying: { x: 0, y: 1, z: 0 } };
    expect(doc.nodes.filter((n) => n.op === "split_at").map((n) => n.pins)).toEqual([pins, pins]);
    expect(doc.nodes.filter((n) => n.op === "pin").map((n) => [n.index, n.pins])).toEqual([[0, pins], [1, pins]]);
    expect(pinA!.printedUpDirection).toEqual([0, 1, 0]);
    expect(doc.requires?.map((r) => r.feature)).toContain("loose-pins");
  });

  test("across an upright cut they lie as the part stands, and take the brief's gap", () => {
    const [left, right] = box(60, 60, 80).splitAt(0, { up: "x", pins: { count: 1, across: 8, deep: 12 } });
    brief({ jointGapMm: 0.3 });
    const cut = build({ left, right }).nodes.find((n) => n.op === "split_at");
    expect(cut?.pins).toEqual({ count: 1, across: 8, deep: 12, gap: 0.3, lying: { x: 0, y: 0, z: 1 } });
  });

  test("what is no pin is refused with one that is", () => {
    const cut = (options: object) => () => box(60, 60, 80).splitAt(0, options);
    expect(cut({ pins: 0 })).toThrow("1 to 12");
    expect(cut({ pins: { count: 2, diameter: 8 } })).toThrow('write across instead');
    expect(cut({ pins: 2, seam: "puzzle" })).toThrow("leave one of the two out");
    expect(cut({ pins: { count: 2, across: 8, outline: [[-4, -3], [4, -3], [0, 4]] } })).toThrow("leave `across` out");
  });
});

describe("a number on both sides of a cut", () => {
  const marks = (doc: ReturnType<typeof build>) => doc.nodes.filter((n) => n.op === "mark").map((n) => [n.out, n.toward]);

  test("goes on the hidden faces, one looking up and one down", () => {
    const [lower, upper] = box(60, 60, 80).splitAt(0, { mark: true });
    const doc = build({ lower, upper });
    expect(marks(doc)).toEqual([[{ x: 0, y: 0, z: 1 }, undefined], [{ x: 0, y: 0, z: -1 }, undefined]]);
    expect(doc.requires?.map((r) => r.feature)).toContain("cut-marks");
  });

  test("by a seam it goes on the side that lies on the bed, near the seam", () => {
    const [left, right] = rail().splitAt(0, { up: "x", seam: "puzzle", mark: "A" });
    const bed = { x: 0, y: 0, z: -1 };
    expect(marks(build({ left, right }))).toEqual([[bed, { x: 1, y: 0, z: 0 }], [bed, { x: -1, y: 0, z: 0 }]]);
  });

  test("true takes the next number, and only cuts asked to are counted", () => {
    const drawn = (doc: ReturnType<typeof build>) => JSON.stringify(doc.nodes.filter((n) => n.op === "extrude"));
    const [a, rest] = rail().splitAt(-60, { up: "x", mark: true });
    const [plain, last] = rest.splitAt(0, { up: "x" });
    const [b, c] = last.splitAt(60, { up: "x", mark: true });
    const counted = drawn(build({ b, c }));
    const [twoA, twoB] = last.splitAt(60, { up: "x", mark: "2" });
    expect(counted).toBe(drawn(build({ b: twoA, c: twoB })));
    expect(drawn(build({ a, plain }))).not.toBe(counted);
    expect(() => rail().splitAt(0, { mark: 3 as unknown as string })).toThrow('mark: "A"');
  });
});

describe("pieces that drop into a body", () => {
  test("the body is cut by each piece's pocket, and each piece steps in by the gap", () => {
    const { tile, star } = dropIn({ tile: box(40, 40, 10), star: box(10, 10, 4).at(0, 0, 3).material({ color: "#f2c14e" }) });
    brief({ jointGapMm: 0.15 });
    const doc = build({ tile, star });
    const stepped = doc.nodes.find((n) => n.op === "step_in");
    const pocket = doc.nodes.findIndex((n) => n.op === "pocket_for");
    expect(stepped?.gap).toBe(0.15);
    expect(doc.nodes[pocket]?.child).toBe(stepped?.child);
    expect(doc.nodes.find((n) => n.op === "difference")?.tools).toEqual([pocket]);
    expect(doc.requires?.map((r) => r.feature)).toContain("drop-in");
  });

  test("what is no set of bodies is refused with one that is", () => {
    expect(() => dropIn({ tile: box(4, 4, 4) })).toThrow("dropIn({ body, coat, ear })");
    expect(() => dropIn({ a: box(4, 4, 4), b: box(1, 1, 1) }, { room: 0.2 } as object)).toThrow("write gap instead");
    expect(() => dropIn(box(4, 4, 4) as never)).toThrow("object naming each");
  });
});
