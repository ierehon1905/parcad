import { beforeEach, describe, expect, test } from "bun:test";
import * as dsl from "./dsl";
import { INCH_FASTENERS, inchScrew } from "./dsl/inch";
import { box, brief, build, clearance, counterbore, countersink, holeCoupon, holeDiameter, holeFor, tapDrill, threadedRod } from "./dsl";

const IN = 25.4;

/** Numbered and lettered twist drills, inches. */
const DRILL = {
  "#50": 0.07, "#43": 0.089, "#36": 0.1065, "#29": 0.136, "#25": 0.1495, "#21": 0.159, "#7": 0.201, "#3": 0.213, F: 0.257, I: 0.272, Q: 0.332,
  "#38": 0.1015, "#32": 0.116, "#31": 0.12, "#30": 0.1285, "#27": 0.144, "#23": 0.154, "#18": 0.1695, "#15": 0.18, "#13": 0.185, "#9": 0.196, "#5": 0.2055, "#2": 0.221, B: 0.238,
};

/** ASME B18.2.8 as the drill for each fit, close, normal, loose: a second reading of the standard, apart from the table's own. */
const CLEARANCE_DRILLS: Record<string, [number, number, number]> = {
  "#2": [3 / 32, DRILL["#38"], DRILL["#32"]],
  "#4": [DRILL["#31"], DRILL["#30"], DRILL["#27"]],
  "#6": [DRILL["#23"], DRILL["#18"], DRILL["#13"]],
  "#8": [DRILL["#15"], DRILL["#9"], 0.213],
  "#10": [DRILL["#5"], DRILL["#2"], DRILL.B],
  "1/4": [17 / 64, 9 / 32, 19 / 64],
  "5/16": [21 / 64, 11 / 32, 23 / 64],
  "3/8": [25 / 64, 13 / 32, 27 / 64],
  "1/2": [17 / 32, 9 / 16, 39 / 64],
};

/** ASME B18.3 in inches: a cap screw's head, its counterbore, and a flat head at its sharp edge. */
const HEADS: Record<string, [number, number, number]> = {
  "#2": [0.14, 3 / 16, 0.197],
  "#4": [0.183, 7 / 32, 0.255],
  "#6": [0.226, 9 / 32, 0.307],
  "#8": [0.27, 5 / 16, 0.359],
  "#10": [0.312, 3 / 8, 0.411],
  "1/4": [0.375, 7 / 16, 0.531],
  "5/16": [0.469, 17 / 32, 0.656],
  "3/8": [0.562, 5 / 8, 0.781],
  "1/2": [0.75, 13 / 16, 0.938],
};

const TAP_DRILLS: Record<string, number> = {
  "#2-56": DRILL["#50"], "#4-40": DRILL["#43"], "#6-32": DRILL["#36"], "#8-32": DRILL["#29"], "#10-24": DRILL["#25"], "#10-32": DRILL["#21"],
  "1/4-20": DRILL["#7"], "1/4-28": DRILL["#3"], "5/16-18": DRILL.F, "5/16-24": DRILL.I, "3/8-16": 5 / 16, "3/8-24": DRILL.Q, "1/2-13": 27 / 64, "1/2-20": 29 / 64,
};

beforeEach(() => {
  dsl.__parcadTakeNotes();
});

describe("the inch table", () => {
  test("has each size in the three readings below and no other", () => {
    expect(Object.keys(CLEARANCE_DRILLS).sort()).toEqual(Object.keys(INCH_FASTENERS).sort());
    expect(Object.keys(HEADS).sort()).toEqual(Object.keys(INCH_FASTENERS).sort());
    const threads = Object.entries(INCH_FASTENERS).flatMap(([size, screw]) => Object.keys(screw.threads).map((n) => `${size}-${n}`));
    expect(Object.keys(TAP_DRILLS).sort()).toEqual(threads.sort());
  });

  test.each(Object.keys(INCH_FASTENERS))("%s agrees with the standards read in inches", (size) => {
    const screw = INCH_FASTENERS[size];
    const nominal = size.startsWith("#") ? 0.06 + 0.013 * Number(size.slice(1)) : size.split("/").map(Number).reduce((a, b) => a / b);
    expect(screw.diameter).toBeCloseTo(nominal * IN, 6);
    // The two readings of the clearance table round to a drill or to the increment: 0.05 mm apart at most.
    CLEARANCE_DRILLS[size].forEach((drill, i) => expect(Math.abs([screw.close, screw.normal, screw.free][i] - drill * IN)).toBeLessThan(0.051));
    // Half a hundredth is the table's own rounding; a head is given to a thousandth of an inch.
    HEADS[size].forEach((inches, i) => expect(Math.abs([screw.head, screw.counterbore, screw.csink][i] - inches * IN)).toBeLessThan(0.0131));
    for (const [count, { tap }] of Object.entries(screw.threads)) expect(Math.abs(tap - TAP_DRILLS[`${size}-${count}`] * IN)).toBeLessThan(0.006);
  });

  test("its sizes are in order: the tap drill, the screw, its fits, its head, its recesses", () => {
    for (const { diameter, close, normal, free, head, counterbore: bore, csink, threads } of Object.values(INCH_FASTENERS)) {
      const taps = Object.values(threads).map((t) => t.tap);
      const sizes = [...taps, diameter, close, normal, free, head, bore];
      expect(sizes).toEqual([...sizes].sort((a, b) => a - b));
      expect(csink).toBeGreaterThan(head);
    }
  });
});

describe("an inch size's name", () => {
  test.each([
    ['1/4-20', "1/4-20"], ['1/4"-20', "1/4-20"], ['1/4"-20 UNC', "1/4-20"], ["1/4-20UNC", "1/4-20"], ["1/4 UNF", "1/4-28"], [" 1/4 in - 28 ", "1/4-28"],
    ["#6-32", "#6-32"], ["6-32", "#6-32"], ["No. 6-32", "#6-32"], ["no 6-32 unc", "#6-32"], ["10-32", "#10-32"], ["#10 UNF", "#10-32"],
  ])("%p is %s", (written, name) => {
    expect(inchScrew(written)?.thread?.name).toBe(name);
  });

  test.each(['1/4', '1/4"', "1/4 inch", "#8", "No. 8"])("%p names a screw and not its thread", (written) => {
    expect(inchScrew(written)).toMatchObject({ size: written.includes("8") ? "#8" : "1/4" });
    expect(inchScrew(written)?.thread).toBeUndefined();
  });

  test.each(["6", "10", "1/4-", "0.25-20", "1/4-20-2A", "1/4-20 normal", "7/64", "#3-48", "M6", ""])("%p is refused, never read as another", (written) => {
    expect(() => clearance(written === "M6" ? "M6x1" : written)).toThrow(/no fastener data for .*M20, and in inches #2-56, .*1\/2-20\. /);
  });

  test("with a thread the size does not have, or a series against its count, lists the ones there are", () => {
    expect(() => clearance("1/4-24")).toThrow('no thread data for 1/4-24: parcad has 1/4 as "1/4-20" (UNC) or "1/4-28" (UNF)');
    expect(() => tapDrill("1/4-28 UNC")).toThrow('parcad has 1/4 as "1/4-20" (UNC) or "1/4-28" (UNF)');
  });

  test("left unquoted is a number, 0.25, and is refused as one", () => {
    expect(() => holeFor((1 / 4) as never, 6)).toThrow('a screw\'s size is its name in quotes, "M5" or "1/4-20"; got 0.25');
  });
});

describe("the helpers on an inch screw", () => {
  test("size each hole from its standard", () => {
    expect([clearance("1/4-20", "close"), clearance("1/4-20"), clearance("1/4-20", "free")]).toEqual([6.75, 7.14, 7.54]);
    expect([tapDrill("1/4-20"), tapDrill("1/4-28")]).toEqual([5.11, 5.41]);
    expect(counterbore("1/4-20")).toEqual({ diameter: 11.11, depth: 6.35 });
    expect(holeDiameter("#8", "countersink")).toBe(9.12);
    expect(holeDiameter("#8", "self-tap")).toBe(3.33248);
  });

  test("a tap or a modelled thread needs the thread, which nothing else does", () => {
    expect(clearance('1/4"')).toBe(7.14);
    for (const ask of [() => tapDrill("1/4"), () => holeFor("1/4", 6, { tapped: true }), () => threadedRod("1/4", 9)]) {
      expect(ask).toThrow('"1/4" does not say which thread: write "1/4-20" (UNC) or "1/4-28" (UNF)');
    }
    expect(build(threadedRod("1/4-20", 9)).nodes[0]).toEqual(build(threadedRod({ diameter: 6.35, pitch: 25.4 / 20 }, 9)).nodes[0]);
  });

  test("a countersink is 82°, unless told otherwise, and a metric one stays 90°", () => {
    const slope = (shape: dsl.Shape) => {
      const cone = build(shape).nodes.find((n) => n.op === "revolve") as unknown as { profile: [number, number][] };
      const [tip, rim] = cone.profile;
      return (2 * Math.atan(rim[0] / (rim[1] - tip[1])) * 180) / Math.PI;
    };
    expect(slope(countersink("#8"))).toBeCloseTo(82, 9);
    expect(slope(countersink("#8", 100))).toBeCloseTo(100, 9);
    expect(slope(countersink("M4"))).toBeCloseTo(90, 9);
    expect(slope(countersink(9))).toBeCloseTo(90, 9);
  });

  test("a tested size in the brief is found however the screw is written, and its thread matters to a tap alone", () => {
    const because = "coupon, PLA";
    brief({ holeFits: { '1/4"-20 UNC normal': { diameter: 7.3, because }, "1/4-20 tap": { diameter: 5.3, because } } });
    expect([clearance("1/4"), clearance("1/4-28"), tapDrill("1/4-20 UNC"), tapDrill("1/4-28")]).toEqual([7.3, 7.3, 5.3, 5.41]);
  });

  test("the brief refuses a size the screw could not use, by the inch standard's name", () => {
    const stated = (hole: string, diameter: number) => () => brief({ holeFits: { [hole]: { diameter, because: "coupon" } } });
    expect(stated("1/4 normal", 6)).toThrow("the 1/4 screw is Ø6.35, so it would not pass; a clearance is wider than the screw, 7.14 by ASME B18.2.8 normal");
    expect(stated("#8 counterbore", 6)).toThrow("the #8 socket head is Ø6.86, so it would not go in");
    expect(stated("#8 tip", 3.4)).toThrow('did you mean "#8 tap"?');
  });

  test("a size a script adds under an inch name is never read as that many millimetres", () => {
    const table = dsl.METRIC_FASTENERS as Record<string, (typeof dsl.METRIC_FASTENERS)[string]>;
    table["#5"] = { pitch: 0.635, tap: 2.6, close: 3.4, normal: 3.6, free: 4, head: 5.2, csink: 7.1 };
    try {
      expect(clearance("#5")).toBe(3.6);
      expect(counterbore("#5").depth).toBeNaN();
    } finally {
      delete table["#5"];
    }
  });

  test("the reply names the hole and its standard, and a coupon tries it", () => {
    dsl.__parcadRunPart(() => {
      dsl.__parcadTakeNotes();
      return build(box(30, 30, 6).cut(holeFor("#8-32", 6).at(0, 0, 3), holeFor("#8-32", 6, { tapped: true }).at(9, 0, 3)));
    }, () => true);
    expect(dsl.__parcadTakeHoles().map((h) => [h.hole, h.drawn_mm, h.standard])).toEqual([
      ["#8 normal", 4.96, "ASME B18.2.8 normal"],
      ["#8-32 tap", 3.45, "usual UNC tap drill"],
    ]);
    expect(() => build(holeCoupon({ fits: ["#8 countersink"], above: 0.2 }))).not.toThrow();
  });
});
