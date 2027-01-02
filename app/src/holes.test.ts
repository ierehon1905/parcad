import { beforeEach, describe, expect, test } from "bun:test";
import * as dsl from "./dsl";
import { readFile } from "./modules";
import { box, brief, clearance, counterbore, countersink, cylinder, holeCoupon, holeDiameter, holeFor, tapDrill, threadedHole } from "./dsl";

/** A part as the sandbox runs it: its graph, and beside it the holes its helpers sized, traced to the primitives they became. */
function run(part: () => dsl.Part, trace: () => boolean = () => true) {
  const doc = dsl.__parcadRunPart(() => {
    dsl.__parcadTakeNotes();
    return dsl.build(part());
  }, trace);
  return { doc, holes: dsl.__parcadTakeHoles() };
}

/** The tested pilot and the shrink a coupon gave, as a brief states them. */
const PRINTER = {
  holesPrintSmallerByMm: 0.1,
  drawHolesLarger: true,
  holeFits: { "M2 self-tap": { diameter: 1.75, because: "coupon, PLA, 2026-12-14" } },
};

const plate = () => box(30, 20, 5).at(0, 0, 2.5);

beforeEach(() => {
  dsl.__parcadTakeNotes();
});

describe("the graph", () => {
  test("says nothing of holes, calibrated or not: any host reads it", () => {
    const plain = run(() => plate().cut(holeFor("M3", 5, { through: true }).at(0, 0, 5)));
    expect(Object.keys(plain.doc).sort()).toEqual(["nodes", "root", "units"]);
    const sized = run(() => {
      brief(PRINTER);
      return plate().cut(holeFor("M3", 5, { through: true }).at(0, 0, 5));
    });
    expect(sized.doc.brief).toEqual({ holesPrintSmallerByMm: 0.1 });
    expect(sized.doc.requires?.map((r) => r.feature)).toEqual(["part-brief"]);
    const only = run(() => {
      brief({ holeFits: PRINTER.holeFits });
      return plate();
    });
    expect(Object.keys(only.doc).sort()).toEqual(["nodes", "root", "units"]);
  });

  test("marks the cutter a helper drew with its call, for a cut to refuse one that only scraped", () => {
    const { doc } = run(() =>
      plate().cut(
        holeFor("M3", 5, { through: true }).at(0, 0, 5),
        holeFor("M3", 12.7 / 3).at(8, 0, 5),
        countersink("M3").at(0, 0, 5),
        countersink(6.72, 82).at(8, 0, 5),
        threadedHole("M2.5", 6, { through: true }).at(-8, 0, 5),
        cylinder(clearance("M2") / 2, 8),
      ),
    );
    const marks = doc.nodes.filter((n) => ["cylinder", "revolve", "thread"].includes(n.op as string)).map((n) => n.hole_cutter);
    expect(marks).toEqual([
      { call: 'holeFor("M3", 5, {...})', overshoot: 0.5 },
      { call: 'holeFor("M3", 4.233333)', overshoot: 0.5 },
      { call: 'countersink("M3")', overshoot: 0.5 },
      { call: "countersink(6.72, 82)", overshoot: 0.5 },
      { call: 'threadedHole("M2.5", 6, {...})', overshoot: 0.5 },
      undefined,
    ]);
    expect(doc.requires).toBeUndefined();
  });

  test("carries a helper's number as it is, never with a trace's signature", () => {
    const { doc, holes } = run(() => plate().cut(cylinder(clearance("M2") / 2, 8)));
    expect(doc.nodes.find((n) => n.op === "cylinder")?.r).toBe(1.2);
    expect(holes).toMatchObject([{ hole: "M2 normal", drawn_mm: 2.4, from: "uncalibrated", nodes: [expect.any(Number)] }]);
  });
});

describe("a saved part that states holesPrintSmallerByMm", () => {
  test("draws what it drew before, until its brief says drawHolesLarger", () => {
    brief({ holesPrintSmallerByMm: 0.1 });
    expect(clearance("M3") + 0.1).toBe(3.5);
    brief({ holesPrintSmallerByMm: 0.1, drawHolesLarger: false });
    expect(clearance("M3")).toBe(3.4);
  });
  test("drawHolesLarger without the number is refused, naming it", () => {
    expect(() => brief({ drawHolesLarger: true })).toThrow(/larger by holesPrintSmallerByMm, which this brief does not state/);
  });
});

describe("a hole sized for the printer the brief describes", () => {
  test("is the standard's size with nothing said", () => {
    expect([holeDiameter("M2", "self-tap"), clearance("M3"), tapDrill("M6"), holeDiameter("M3", "counterbore")]).toEqual([1.6, 3.4, 5, 6.5]);
  });

  test("a countersink is ISO 10642's head at its sharp edge, for every size", () => {
    // Read from fastener makers' tables of that paid standard; one of them lists M2 and M2.5.
    const WIDEST_HEAD_MM = { M2: 4.7, "M2.5": 5.88, M3: 6.72, M4: 8.96, M5: 11.2, M6: 13.44, M8: 17.92, M10: 22.4, M12: 26.88, M16: 33.6, M20: 40.32 };
    const sizes = Object.keys(dsl.METRIC_FASTENERS).map((key) => key.replace("_", "."));
    const { holes } = run(() => plate().cut(...sizes.map((size) => countersink(size).at(0, 0, 5))));
    expect(Object.fromEntries(holes.map((h) => [h.hole.split(" ")[0], h.drawn_mm]))).toEqual(WIDEST_HEAD_MM);
    expect(new Set(holes.map((h) => h.standard))).toEqual(new Set(["ISO 10642 head"]));
  });

  test("adds the stated shrink on the diameter, to the micron, and never to a depth", () => {
    brief({ holesPrintSmallerByMm: 0.1, drawHolesLarger: true });
    expect(clearance("M2", "free")).toBe(2.7);
    expect(counterbore("M3")).toEqual({ diameter: 6.6, depth: 3 });
  });

  test("draws a tested diameter as it is, never adding the shrink to it", () => {
    const { holes } = run(() => {
      brief(PRINTER);
      expect(holeDiameter("M3", "self-tap")).toBe(2.5);
      return plate().cut(holeFor("M2", 4, { fit: "self-tap" }).at(0, 0, 5));
    });
    expect(holes.find((h) => h.hole === "M2 self-tap")).toMatchObject({ nominal_mm: 1.6, drawn_mm: 1.75, from: "holeFits", because: "coupon, PLA, 2026-12-14" });
  });

  test("a sideways hole takes its own tested diameter, else the upright one's", () => {
    brief({ holeFits: { ...PRINTER.holeFits, "M3 free sideways": { diameter: 3.85, because: "coupon's side row" } } });
    expect(holeDiameter("M2", "self-tap", { sideways: true })).toBe(1.75);
    expect(holeDiameter("M3", "free", { sideways: true })).toBe(3.85);
    expect(holeDiameter("M3", "free")).toBe(3.6);
  });

  test("a brief written after the holes still sizes them, and the first run stops at it", () => {
    let lines = 0;
    const { doc, holes } = run(() => {
      const pilot = holeDiameter("M2", "self-tap");
      brief(PRINTER);
      lines += 1;
      return plate().cut(cylinder(pilot / 2, 6));
    }, () => false);
    expect(doc.nodes.filter((n) => n.op === "cylinder").map((n) => n.r)).toEqual([0.875]);
    expect(holes).toMatchObject([{ hole: "M2 self-tap", drawn_mm: 1.75, from: "holeFits" }]);
    expect(lines).toBe(1);
  });

  test("a runner that does not run it again refuses it, naming the fix", () => {
    holeDiameter("M2", "self-tap");
    expect(() => brief(PRINTER)).toThrow(/sized before the brief was reached: Ø1.6 where the brief says Ø1.75. Call brief\(\) before the first hole helper/);
  });

  test("a head's recess is a kind of hole too, and its diameter a number", () => {
    brief({ holeFits: { "M3 countersink": { diameter: 6.3, because: "as printed" } } });
    expect(holeDiameter("M3", "countersink")).toBe(6.3);
    expect(() => clearance("M3", "counterbore" as never)).toThrow(/the head's counterbore is counterbore\("M3"\), its diameter holeDiameter\("M3", "counterbore"\)/);
  });
});

describe("which primitive is which hole", () => {
  // M2's clearance and M3's pilot are both 2.4.
  const colliding = () => {
    const screw = clearance("M2");
    const pilot = holeDiameter("M3", "self-tap");
    return plate()
      .cut(cylinder(pilot / 2, 12).at(-8, 0, 0))
      .cut(cylinder(screw / 2, 12).at(8, 0, 0))
      .cut(cylinder(pilot / 2, 12).at(0, 0, 0))
      .cut(cylinder(1.2, 12).at(0, 8, 0)); // a Ø2.4 hole of the script's own
  };
  const cylinders = (doc: dsl.Doc) => doc.nodes.flatMap((n, id) => (n.op === "cylinder" ? [id] : []));

  test("follows the number to its call, not its size", () => {
    const { doc, holes } = run(colliding);
    const [left, right, middle] = cylinders(doc);
    expect(holes.map((h) => [h.hole, h.nodes])).toEqual([["M2 normal", [right]], ["M3 self-tap", [left, middle]]]);
  });

  test("names both where the trace could not run", () => {
    const { doc, holes } = run(colliding, () => false);
    expect(holes.map((h) => [h.hole, h.standard, h.nodes])).toEqual([["M2 normal or M3 self-tap", "ISO 273 medium or EJOT PT for ABS, 0.8 × d", cylinders(doc)]]);
  });

  test("names both where the script throws on a signed number", () => {
    const { holes } = run(() => {
      if (clearance("M2") !== 2.4) throw new Error("not the number I know");
      return colliding();
    });
    expect(holes.map((h) => h.hole)).toEqual(["M2 normal or M3 self-tap"]);
  });

  test("keeps what the script added by hand with the hole it added it to", () => {
    const { doc, holes } = run(() => plate().cut(cylinder((clearance("M3") + 0.1) / 2, 8)));
    expect(holes).toMatchObject([{ hole: "M3 normal", drawn_mm: 3.4, nodes: cylinders(doc) }]);
  });

  test("a diameter passed as a radius is the hole's, and said to be one", () => {
    const { doc, holes } = run(() => plate().cut(cylinder(clearance("M3"), 8)));
    expect(holes).toMatchObject([{ hole: "M3 normal", radius_nodes: cylinders(doc) }]);
    expect(holes[0].nodes).toBeUndefined();
  });

  test("a countersink named by its thread is one; a cone given a number is the script's", () => {
    const { holes } = run(() => plate().cut(countersink("M3").at(0, 0, 5)).cut(countersink(6.72).at(8, 0, 5)));
    expect(holes.map((h) => [h.hole, h.drawn_mm, h.nodes?.length])).toEqual([["M3 countersink", 6.72, 1]]);
  });

  test("a trace leaves the run it traced as it was", () => {
    let ran = 0;
    run(() => {
      ran += 1;
      dsl.note("screw", clearance("M3"));
      return plate().cut(cylinder(clearance("M3") / 2, 8));
    });
    expect(ran).toBe(2);
    expect(dsl.__parcadTakeNotes().values).toEqual([{ label: "screw", value: 3.4 }]);
  });
});

describe("an imported part", () => {
  const library = (files: Record<string, string>) => {
    dsl.__parcadReadFilesWith({
      read: (part, file) => files[`${part}/${file}`],
      body: (_part, file, source, isModule) => readFile(file, source, isModule).body,
    });
    dsl.__parcadReadPartsWith((name) => files[`${name}/part.js`], dsl as Record<string, unknown>);
  };
  const OWN = 'brief({ holeFits: { "M2 self-tap": { diameter: 1.75, because: "its own coupon" } } });';
  const radii = (part: () => dsl.Part) => run(part).doc.nodes.filter((n) => n.op === "cylinder").map((n) => n.r);

  test("draws its holes by its own brief, as it does alone, wherever that brief stands", () => {
    library({
      "spacer/part.js": `const d = holeDiameter("M2", "self-tap");\n${OWN}\nreturn box(8, 8, 5).cut(cylinder(d / 2, 8));`,
      "stand/part.js": `import { D } from "./sizes.js";\n${OWN}\nreturn box(8, 8, 5).cut(cylinder(D / 2, 8));`,
      "stand/sizes.js": 'export const D = holeDiameter("M2", "self-tap");',
    });
    expect(radii(() => dsl.importPart("spacer"))).toEqual([0.875]);
    expect(radii(() => dsl.importPart("stand"))).toEqual([0.875]);
    expect(dsl.__parcadTakeNotes().values).toEqual([]);
  });

  test("by the importer's where the importer says how that hole, or every hole, is drawn", () => {
    library({ "spacer/part.js": `${OWN}\nconst pilot = holeFor("M2", 5, { fit: "self-tap" });\nreturn box(8, 8, 5).cut(pilot, holeFor("M3", 5).at(20, 0, 0));` });
    const importer = (stated: dsl.Brief) => () => {
      const spacer = dsl.importPart("spacer");
      brief(stated);
      return spacer;
    };
    expect(radii(importer({ material: "PETG" }))).toEqual([0.875, 1.7]);
    expect(radii(importer({ holeFits: { "M2 self-tap": { diameter: 1.9, because: "this printer" } } }))).toEqual([0.95, 1.7]);
    expect(radii(importer({ holesPrintSmallerByMm: 0.2, drawHolesLarger: true }))).toEqual([0.875, 1.8]);
  });
});

describe("what a brief's holeFits refuses", () => {
  const refused = (holeFits: unknown) => () => brief({ holeFits } as never);
  test("a number alone: how it was found goes with it", () => {
    expect(refused({ "M2 self-tap": 1.75 })).toThrow(/a number alone; give how it was found too, "M2 self-tap": \{ diameter: 1.75, because/);
    expect(refused({ "M2 self-tap": { diameter: 1.75 } })).toThrow(/needs because/);
  });
  test("a kind of hole it does not know, with the one meant; a spelling of one it knows is that one", () => {
    expect(refused({ "M2 tapping": { diameter: 1.75, because: "coupon" } })).toThrow(/did you mean "M2 tap"\?/);
    expect(refused({ "M7 free": { diameter: 7.5, because: "coupon" } })).toThrow(/no fastener data for M7/);
    for (const [spelling, size] of [["m2 Self_Tap", "M2"], ["M3 self tap", "M3"], ["M4 selftap  sideways", "M4"]] as const) {
      dsl.__parcadTakeNotes();
      const pilot = { M2: 1.7, M3: 2.6, M4: 3.4 }[size];
      brief({ holeFits: { [spelling]: { diameter: pilot, because: "coupon" } } });
      expect(holeDiameter(size, "self-tap", { sideways: spelling.endsWith("sideways") })).toBe(pilot);
    }
  });
  test("a diameter the hole could not work at, and not one a printer narrows into working", () => {
    expect(refused({ "M2 self-tap": { diameter: 2.6, because: "coupon" } })).toThrow(/over 2.5, the Ø2 screw plus the most any printer was measured to take off a hole/);
    expect(refused({ "M2 self-tap": { diameter: 1.3, because: "coupon" } })).toThrow(/under 1.4, 0.7 × d/);
    expect(refused({ "M3 normal": { diameter: 2.9, because: "coupon" } })).toThrow(/it would not pass; a clearance is wider than the screw, 3.4 by ISO 273/);
    expect(refused({ "M3 counterbore": { diameter: 5.4, because: "coupon" } })).toThrow(/socket head is Ø5.5/);
    brief({ holeFits: { "M2 self-tap": { diameter: 2.1, because: "Bambu Lab's table, PLA" } } });
    expect(holeDiameter("M2", "self-tap")).toBe(2.1);
  });
  test("horizontal and vertical, in a name or an option, which name the axis to some and the opening to Bambu Lab", () => {
    for (const side of ["horizontal", "vertical"]) {
      expect(refused({ [`M2 self-tap ${side}`]: { diameter: 1.75, because: "coupon" } })).toThrow(/read both ways.*"M2 self-tap sideways" for a hole lying on its side/);
      const option = { [side]: true } as never;
      for (const ask of [() => holeDiameter("M2", "self-tap", option), () => counterbore("M3", option), () => holeFor("M2", 4, option), () => holeCoupon({ fits: ["M2 free"], ...(option as object) })]) {
        expect(ask).toThrow(/read both ways, as the hole's axis and, by Bambu Lab, as its opening; write sideways: true for a hole lying on its side/);
      }
    }
  });
});

describe("what the helpers refuse", () => {
  test("a fit a clearance does not have points at the helper that has it", () => {
    expect(() => clearance("M3", "self-tap" as never)).toThrow(/holeDiameter\("M3", "self-tap"\)/);
    expect(() => holeFor("M3", 5, { fit: "loose" as never })).toThrow(/holeFor's fit is one of "close", "normal", "free", "tap" and "self-tap"; got "loose"/);
  });
  test("a diameter written out for one hole says where it came from", () => {
    expect(() => holeFor("M2", 4, { fit: "self-tap", diameter: 1.75 })).toThrow(/no because; a size written out says where it came from/);
    const { holes } = run(() => plate().cut(holeFor("M2", 4, { fit: "self-tap", diameter: 1.8, because: "this boss splits" }).at(0, 0, 5)));
    expect(holes).toMatchObject([{ drawn_mm: 1.8, from: "written", because: "this boss splits" }]);
  });
  test("tapped with a clearance's fit drills for the tap, as it always has", () => {
    const { doc } = run(() => plate().cut(holeFor("M6", 5, { tapped: true, fit: "close" })));
    expect(doc.nodes.find((n) => n.op === "cylinder")?.r).toBe(2.5);
  });
});

describe("holeCoupon", () => {
  test("rows of trials from the standard's to 0.6 over it, past every printer measured, upright and on their side", () => {
    const { doc, holes } = run(() => holeCoupon({ fits: ["M2 self-tap", "M3 countersink"] }));
    const rows = new Map<string, number[]>();
    for (const h of holes) rows.set(h.hole, [...(rows.get(h.hole) ?? []), h.drawn_mm]);
    expect([...rows.keys()]).toEqual(["M2 self-tap", "M2 self-tap sideways", "M3 countersink", "M3 countersink sideways"]);
    expect(rows.get("M2 self-tap")).toEqual([1.6, 1.7, 1.8, 1.9, 2, 2.1, 2.2]);
    expect(rows.get("M3 countersink sideways")).toEqual([6.72, 6.82, 6.92, 7.02, 7.12, 7.22, 7.32]);
    expect(holes.every((h) => h.from === "coupon" && h.nodes?.length === 1 && doc.nodes[h.nodes[0]])).toBe(true);
  });

  test("its trials are the standard's, whatever the brief says", () => {
    const { holes } = run(() => {
      brief(PRINTER);
      return holeCoupon({ fits: ["M2 self-tap"], sideways: false });
    });
    expect(holes.map((h) => h.drawn_mm)).toEqual([1.6, 1.7, 1.8, 1.9, 2, 2.1, 2.2]);
  });

  test("refuses a side row named outright, and a row past fifteen trials", () => {
    expect(() => holeCoupon({ fits: ["M2 self-tap sideways"] })).toThrow(/name the upright hole, "M2 self-tap"/);
    expect(() => holeCoupon({ fits: ["M2 free"], step: 0.02 })).toThrow(/at most 15: a larger step/);
  });
});
