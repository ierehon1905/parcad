import { describe, expect, test } from "bun:test";
import {
  around,
  box,
  build,
  cone,
  countersink,
  clearance,
  counterbore,
  cylinder,
  extrude,
  grid,
  holeFor,
  loft,
  hull,
  line2d,
  ngon,
  polar,
  pipe,
  sweep,
  spurGearOutline,
  spurGearPair,
  sphere,
  repeat,
  revolve,
  Shape,
  tapDrill,
  threadedHole,
  threadedRod,
  type ThreadOptions,
  torus,
  union,
  vesaPattern,
  __parcadLabelledPartKeys,
  __parcadPartBody,
  __parcadShadowedBuiltins,
  __parcadShadowedBuiltinMessage,
} from "./dsl";
import * as everything from "./dsl";

/**
 * The pattern helpers are pure arithmetic, which is exactly why they are worth
 * testing here rather than only through `eval/cases/`: a wrong angle produces a
 * part that still builds, still measures plausibly, and is wrong on a drawing.
 */

/** Round-trip a point through the same formatting the graph would see. */
const near = (a: number, b: number) => Math.abs(a - b) < 1e-9;

describe("polar", () => {
  test("puts the first point on +X and walks anticlockwise", () => {
    const points = polar(4, 10);
    expect(points).toHaveLength(4);
    expect(near(points[0][0], 10)).toBe(true);
    expect(near(points[0][1], 0)).toBe(true);
    expect(near(points[1][0], 0)).toBe(true);
    expect(near(points[1][1], 10)).toBe(true);
  });

  test("straddle offsets by half a step, so nothing lands on a centreline", () => {
    // The ASME bolt-circle convention: four holes at 45°, not at 0°.
    for (const [x, y] of polar(4, 10, { straddle: true })) {
      expect(near(Math.abs(x), Math.abs(y))).toBe(true);
      expect(near(Math.abs(x), 10 * Math.SQRT1_2)).toBe(true);
    }
  });

  test("straddle is exactly a half-step rotation of the plain circle", () => {
    const plain = polar(6, 25, { start: 30 });
    const straddled = polar(6, 25, { straddle: true });
    // 360/6 = 60, so half a step is 30 — the two must coincide.
    for (let i = 0; i < plain.length; i++) {
      expect(near(plain[i][0], straddled[i][0])).toBe(true);
      expect(near(plain[i][1], straddled[i][1])).toBe(true);
    }
  });

  test("every point is on the circle", () => {
    for (const [x, y] of polar(7, 13.7, { start: 11 })) {
      expect(near(Math.hypot(x, y), 13.7)).toBe(true);
    }
  });

  test("refuses a count that is not a positive integer", () => {
    expect(() => polar(0, 10)).toThrow("positive integer");
    expect(() => polar(2.5, 10)).toThrow("positive integer");
  });

  test("feeds repeat() the same way grid() does", () => {
    const doc = build(repeat(cylinder(1, 5), polar(3, 20)));
    // One cylinder, three translations, one union: the shape is shared.
    const ops = doc.nodes.map((n) => n.op);
    expect(ops.filter((op) => op === "cylinder")).toHaveLength(1);
    expect(ops.filter((op) => op === "translate")).toHaveLength(3);
    expect(grid(2, 2, 4, 4)).toHaveLength(4);
  });
});

describe("around", () => {
  test("spins one shape into count copies sharing a single node", () => {
    const doc = build(around(box(2, 2, 2).at(10, 0), 4));
    const ops = doc.nodes.map((n) => n.op);
    expect(ops.filter((op) => op === "cuboid")).toHaveLength(1);
    // Three rotations, not four: the first copy is the shape itself.
    expect(ops.filter((op) => op === "rotate")).toHaveLength(3);
    expect(ops.filter((op) => op === "union")).toHaveLength(1);
  });

  test("steps by 360/count, with no identity rotation for the first copy", () => {
    const doc = build(around(box(1, 1, 1), 4));
    const angles = doc.nodes
      .filter((n) => n.op === "rotate")
      .map((n) => n.degrees as number);
    expect(angles).toEqual([90, 180, 270]);
  });

  test("takes an axis, because not every pattern is about Z", () => {
    const doc = build(around(cylinder(1, 4), 3, "x"));
    const axes = doc.nodes
      .filter((n) => n.op === "rotate")
      .map((n) => n.axis as { x: number; y: number; z: number });
    expect(axes.every((a) => a.x === 1 && a.y === 0 && a.z === 0)).toBe(true);
  });

  test("is equivalent to writing the rotations out by hand", () => {
    const slot = box(3, 3, 20).at(0, 8);
    const byHand = build(
      union(slot, slot.rotate("z", 120), slot.rotate("z", 240)),
    );
    const byHelper = build(around(slot, 3));
    expect(byHelper).toEqual(byHand);
  });

  test("refuses a count that is not a positive integer", () => {
    expect(() => around(box(1, 1, 1), -1)).toThrow("positive integer");
  });
});

describe("revolve", () => {
  test("a cone is a revolved triangle, centred like every other primitive", () => {
    const doc = build(cone(10, 4, 20));
    expect(doc.nodes).toHaveLength(1);
    expect(doc.nodes[0].op).toBe("revolve");
    expect(doc.nodes[0].profile).toEqual([
      [0, -10],
      [10, -10],
      [4, 10],
      [0, 10],
    ]);
  });

  test("a point-ended cone drops the degenerate zero-radius corner", () => {
    const profile = build(cone(6, 0, 12)).nodes[0].profile as [number, number][];
    expect(profile).toHaveLength(3);
    expect(profile.filter(([r]) => r === 0)).toHaveLength(2);
  });

  test("a countersink crosses the face it cuts, at the called-out diameter", () => {
    // The tool has to overshoot: a cutter ending exactly on the face merges
    // into it and the rim stops being an edge the cut generated.
    const doc = build(countersink(10.4, 90));
    const revolveNode = doc.nodes.find((n) => n.op === "revolve")!;
    const translate = doc.nodes.find((n) => n.op === "translate")!;
    const profile = revolveNode.profile as [number, number][];
    const dz = (translate.by as { z: number }).z;

    const top = profile[profile.length - 2];
    expect(top[1] + dz).toBeGreaterThan(0); // above the face
    // 90° included: the radius closes at 1 mm per mm, so the section at the
    // face is exactly the head radius.
    const radiusAtFace = top[0] - (top[1] + dz);
    expect(Math.abs(radiusAtFace - 5.2)).toBeLessThan(1e-9);
  });

  test("refuses a section that crosses the axis or cannot close", () => {
    expect(() => revolve([[1, 0], [2, 0]])).toThrow("at least 3");
    expect(() => revolve([[-1, 0], [2, 0], [0, 3]])).toThrow(">= 0");
    expect(() => cone(5, 5, 0)).toThrow("height must be positive");
    expect(() => countersink(6, 200)).toThrow("between 0 and 180");
  });
});

describe("sections with curves", () => {
  test("arc, round and curve entries reach the graph verbatim", () => {
    const profile = [
      { at: [0, 0] as [number, number], round: 1 },
      [10, 0] as [number, number],
      { through: [12, 5] as [number, number] },
      [10, 10] as [number, number],
      { spline: [[5, 12]] as [number, number][], start: [-1, 0] as [number, number] },
      [0, 10] as [number, number],
    ];
    expect(build(extrude(profile, 2)).nodes[0].profile).toEqual(profile);
  });

  test("a closed spline alone is a section, a lone arc is not", () => {
    expect(() => extrude([{ spline: [[0, 0], [10, 0], [5, 8]] }], 2)).not.toThrow();
    expect(() => extrude([{ through: [0, 1] }], 2)).toThrow("no corners");
  });

  test("a misspelt entry names the vocabulary", () => {
    expect(() => extrude([[0, 0], [5, 0], { thru: [5, 5] } as never, [0, 5]], 2)).toThrow('unknown key "thru"');
    expect(() => revolve([[0, 0], [5, 0], { radius: 0 }, [0, 5]])).toThrow("non-zero");
    expect(() => extrude([[0, 0], [5, 0], { bezier: [[2, 3]], degree: 2 } as never, [0, 5]], 2)).toThrow("bspline only");
  });

  test("a loft may end on a point, and only end on one", () => {
    const circle: [number, number][] | object[] = [[10, 0], { through: [0, 10] }, [-10, 0], { through: [0, -10] }];
    const doc = build(loft([{ z: 0, outline: circle as never }, { z: 10, point: [0, 0] }]));
    expect(doc.nodes[0].sections).toEqual([{ outline: circle, z: 0 }, { z: 10, point: [0, 0] }]);
    expect(() =>
      loft([{ z: 0, point: [0, 0] }, { z: 5, point: [0, 0] }, { z: 10, outline: circle as never }]),
    ).toThrow("only the first or last");
  });

  test("pipe and sweep take a spline path", () => {
    const spline = [[0, 0, 0], [10, 5, 0], [20, 0, 0]] as [number, number, number][];
    expect(build(pipe({ spline }, 2)).nodes[0]).toMatchObject({ op: "sweep", circle: 1, spline: [{ x: 0, y: 0, z: 0 }, { x: 10, y: 5, z: 0 }, { x: 20, y: 0, z: 0 }] });
    expect(() => sweep([[0, 0], [1, 0], [0, 1]], { spline: spline.slice(0, 2) })).toThrow("at least 3");
  });
});

describe("ngon", () => {
  test("across the flats is the inscribed size, across the corners the circumscribed one", () => {
    // 17 mm hex bar fits a 17 mm spanner and measures 19.63 corner to corner.
    const flats = build(ngon(6, 17, 5, { across: "flats" })).nodes[0]
      .profile as [number, number][];
    const corners = build(ngon(6, 17, 5)).nodes[0].profile as [number, number][];

    const radius = ([x, y]: [number, number]) => Math.hypot(x, y);
    expect(near(radius(flats[0]), 17 / 2 / Math.cos(Math.PI / 6))).toBe(true);
    expect(near(radius(corners[0]), 17 / 2)).toBe(true);
  });

  test("area follows the closed form, so the winding and the radius are both right", () => {
    // Shoelace over the emitted outline: a regular n-gon of circumradius R has
    // area n/2 * R^2 * sin(2pi/n), positive when the points run anticlockwise.
    const profile = build(ngon(5, 20, 3)).nodes[0].profile as [number, number][];
    let area = 0;
    for (let i = 0; i < profile.length; i++) {
      const [ax, ay] = profile[i];
      const [bx, by] = profile[(i + 1) % profile.length];
      area += ax * by - bx * ay;
    }
    const expected = (5 / 2) * 10 * 10 * Math.sin((2 * Math.PI) / 5);
    expect(near(area / 2, expected)).toBe(true);
  });

  test("refuses a shape that is not a polygon", () => {
    expect(() => ngon(2, 10, 5)).toThrow("at least 3");
    expect(() => ngon(6.5, 10, 5)).toThrow("whole sides");
    expect(() => extrude([[0, 0], [1, 0]], 2)).toThrow("at least 3");
    expect(() => extrude([[0, 0], [1, 0], [1, 1]], 0)).toThrow("must be positive");
  });
});

describe("mirror", () => {
  test("names the plane by its normal, and shares the shape it reflects", () => {
    const half = box(10, 4, 2).at(8, 0, 0);
    const doc = build(union(half, half.mirror("x")));
    const mirror = doc.nodes.find((n) => n.op === "mirror")!;

    expect(mirror.normal).toEqual({ x: 1, y: 0, z: 0 });
    // One box and one translation, referenced twice: reflecting does not copy.
    expect(doc.nodes.filter((n) => n.op === "cuboid")).toHaveLength(1);
    expect(doc.nodes.filter((n) => n.op === "translate")).toHaveLength(1);
  });

  test("is not a scale of -1", () => {
    // The distinction the graph makes, and the reason mirror is its own op: a
    // uniform -1 is a point inversion, and a non-uniform one is refused.
    const doc = build(box(2, 2, 2).mirror("z"));
    expect(doc.nodes.some((n) => n.op === "scale")).toBe(false);
  });
});

describe("fasteners", () => {
  test("knows the standard diameters, and they are not interchangeable", () => {
    // The three numbers a hole can have for one screw, all different, all
    // correct for a different job: tap it, clear it, or clear it loosely.
    expect(tapDrill("M6")).toBe(5.0);
    expect(clearance("M6", "close")).toBe(6.4);
    expect(clearance("M6")).toBe(6.6);
    expect(clearance("M6", "free")).toBe(7.0);
    expect(counterbore("M6")).toEqual({ diameter: 11, depth: 6 });
    // M2.5 is the one designation with a decimal point in it.
    expect(tapDrill("M2.5")).toBe(2.05);
  });

  test("an unknown size lists the ones it has", () => {
    expect(() => tapDrill("M7")).toThrow("Known sizes");
    expect(() => tapDrill("M7")).toThrow("M6");
  });

  test("a hole cutter crosses the face it enters, and through goes out the far side", () => {
    const blind = build(holeFor("M6", 10));
    const through = build(holeFor("M6", 10, { through: true }));
    const heightOf = (doc: ReturnType<typeof build>) =>
      doc.nodes.find((n) => n.op === "cylinder")!.h as number;

    // 0.5 of overshoot at the entry either way, and 0.5 more at the exit.
    expect(heightOf(blind)).toBe(10.5);
    expect(heightOf(through)).toBe(11);
    // The entry face stays at z = 0: the cutter hangs below it.
    const dz = (build(holeFor("M6", 10)).nodes.find((n) => n.op === "translate")!.by as { z: number }).z;
    expect(near(dz, 0.5 - 10.5 / 2)).toBe(true);
  });

  test("tapped drills the tap size, not the clearance", () => {
    const tapped = build(holeFor("M8", 12, { tapped: true }));
    expect((tapped.nodes.find((n) => n.op === "cylinder")!.r as number) * 2).toBe(6.8);
  });

  test("a threaded rod is centred and shrinks by its clearance; a threaded hole hangs below its face and grows", () => {
    const rod = build(threadedRod("M8", 20, { clearance: 0.2 })).nodes[0];
    expect(rod).toEqual({ op: "thread", diameter: 8, pitch: 1.25, from: -10, to: 10, shift: -0.2 });
    const { hole_cutter: _, ...hole } = build(threadedHole("M2.5", 6, { through: true, hand: "left", clearance: 0.1 })).nodes[0];
    expect(hole).toEqual({ op: "thread", diameter: 2.5, pitch: 0.45, from: -6.5, to: 0.5, hand: "left", shift: 0.1 });
    // The tooth's phase is anchored at z = 0 of the node, so nothing is translated.
    expect(build(threadedHole("M6", 8)).nodes).toHaveLength(1);
    const tripod = build(threadedRod({ diameter: 6.35, pitch: 25.4 / 20 }, 9)).nodes[0];
    expect(tripod.pitch).toBe(1.27);
    expect(build(threadedRod("M8", 10, { pitch: 1 })).nodes[0].pitch).toBe(1);
  });

  test("chamfer finishes the ends it names: a rod's turned down, a hole's opened at the faces", () => {
    const rod = (chamfer?: boolean | "top" | "bottom") => build(threadedRod("M8", 20, { chamfer })).nodes[0];
    const square = { op: "thread", diameter: 8, pitch: 1.25, from: -10, to: 10 };
    expect(rod()).toEqual(square);
    expect(rod(false)).toEqual(square);
    expect(rod(true)).toEqual({ ...square, bottom: "chamfer", top: "chamfer" });
    expect(rod("top")).toEqual({ ...square, top: "chamfer" });
    expect(rod("bottom")).toEqual({ ...square, bottom: "chamfer" });
    const hole = (options: ThreadOptions & { through?: boolean }) => build(threadedHole("M8", 10, options)).nodes[0];
    const mouth = { countersink: { face: 0 } };
    expect(hole({ chamfer: true, through: true })).toMatchObject({ from: -10.5, top: mouth, bottom: { countersink: { face: -10 } } });
    expect(hole({ chamfer: "top", through: true }).bottom).toBeUndefined();
    const blind = hole({ chamfer: true });
    expect(blind.top).toEqual(mouth);
    expect(blind.bottom).toBeUndefined();
    expect(() => threadedHole("M8", 10, { chamfer: "bottom" })).toThrow("this one is blind");
    expect(() => threadedRod("M8", 10, { chamfer: 0.5 as never })).toThrow("Its size follows the thread");
  });

  test("a thread refuses a size it cannot read", () => {
    expect(() => threadedRod("M7", 10)).toThrow("Known sizes");
    expect(() => threadedHole("M6", 8, { clearance: -0.1 })).toThrow("radial allowance");
  });
});

describe("draft", () => {
  test("rides on the extrusion rather than being a separate operation", () => {
    const doc = build(extrude([[0, 0], [10, 0], [10, 10]], 5, { draft: 3 }));
    expect(doc.nodes).toHaveLength(1);
    expect(doc.nodes[0].draft).toBe(3);
  });

  test("ngon passes it through, and a wall angle has to be one", () => {
    expect(build(ngon(6, 20, 10, { across: "flats", draft: 2 })).nodes[0].draft).toBe(2);
    expect(() => extrude([[0, 0], [10, 0], [10, 10]], 5, { draft: 90 })).toThrow(
      "between -90 and 90",
    );
  });
});

describe("torus and pipe", () => {
  test("a torus refuses to pass through its own axis", () => {
    expect(build(torus(30, 4)).nodes[0].sweep).toBe(360);
    expect(() => torus(4, 4)).toThrow("through its own axis");
    expect(() => torus(30, 4, { sweep: 0 })).toThrow("not an arc");
  });

  test("a square-cornered pipe is runs plus one ball per corner", () => {
    const doc = build(pipe([[0, 0, 0], [60, 0, 0], [60, 40, 0]], 10));
    const ops = doc.nodes.map((n) => n.op);
    expect(ops.filter((op) => op === "cylinder")).toHaveLength(2);
    expect(ops.filter((op) => op === "sphere")).toHaveLength(1);
    expect(ops.filter((op) => op === "torus")).toHaveLength(0);
  });

  test("a bend radius replaces the ball with an arc and trims the runs", () => {
    const doc = build(pipe([[0, 0, 0], [60, 0, 0], [60, 40, 0]], 10, { bend: 15 }));
    const ops = doc.nodes.map((n) => n.op);
    expect(ops.filter((op) => op === "sphere")).toHaveLength(0);

    const arc = doc.nodes.find((n) => n.op === "torus")!;
    expect(arc.major).toBe(15);
    expect(near(arc.sweep as number, 90)).toBe(true);
    // A 90 degree bend of radius 15 eats 15 mm of straight at each end, so the
    // 60 mm run is 45 and the 40 mm run is 25.
    const lengths = doc.nodes.filter((n) => n.op === "cylinder").map((n) => n.h as number);
    expect(lengths.sort((a, b) => a - b)).toEqual([25, 45]);
  });

  test("a bend that does not fit says how big one would", () => {
    // 10 mm of straight cannot carry a 15 mm radius through a right angle.
    expect(() => pipe([[0, 0, 0], [10, 0, 0], [10, 40, 0]], 10, { bend: 15 })).toThrow(
      "does not fit",
    );
    expect(() => pipe([[0, 0, 0], [10, 0, 0], [10, 40, 0]], 10, { bend: 15 })).toThrow("10.00 mm");
  });

  test("a helical or tapered pipe is one round sweep, not runs and arcs", () => {
    const spring = build(pipe({ helix: { radius: 10, pitch: 5, height: 15, hand: "left" } }, 2));
    expect(spring.nodes).toHaveLength(1);
    expect(spring.nodes[0]).toMatchObject({
      op: "sweep",
      circle: 1,
      helix: { radius: 10, pitch: 5, turns: 3, hand: "left" },
    });
    expect(spring.nodes[0].path).toBeUndefined();

    const strand = build(pipe([[0, 0, 0], [40, 0, 0], [40, 40, 0]], 6, { bend: 10, taper: 0.25 }));
    expect(strand.nodes).toHaveLength(1);
    expect(strand.nodes[0]).toMatchObject({ op: "sweep", circle: 3, bend: 10, taper: 0.25 });

    // Untapered stays the exact composition.
    expect(build(pipe([[0, 0, 0], [0, 0, 40]], 6)).nodes[0].op).toBe("cylinder");
  });

  test("a helix or taper that is not one is refused before the graph", () => {
    expect(() => pipe({ helix: { radius: 10, pitch: 5 } }, 2)).toThrow("turns or height");
    expect(() => pipe({ helix: { radius: 10, pitch: 5, turns: 2 } }, 2, { bend: 3 })).toThrow("no corners");
    expect(() => sweep([[0, 0], [1, 0], [0, 1]], [[0, 0, 0], [0, 0, 9]], { taper: 0 })).toThrow("more than 0");
  });
});

describe("vesaPattern", () => {
  test("is the square pattern centred on the origin", () => {
    expect(vesaPattern(100).map(([x, y]) => [Math.abs(x), Math.abs(y)])).toEqual([
      [50, 50], [50, 50], [50, 50], [50, 50],
    ]);
    expect(vesaPattern(75).length).toBe(4);
  });

  test("refuses a size that is not a VESA pattern", () => {
    expect(() => vesaPattern(90 as 75)).toThrow(/75, 100 or 200/);
  });
});

describe("line2d", () => {
  test("offsets to the left of travel and meets another line where geometry says", () => {
    const base = line2d([0, 0], [10, 0]);
    expect(base.offset(2).from).toEqual([0, 2]);
    expect(base.offset(-2).to).toEqual([10, -2]);
    const up = line2d([4, -5], 90);
    expect(up.meet(base).map((v) => +v.toFixed(9))).toEqual([4, 0]);
    expect(base.pointAt(3)).toEqual([3, 0]);
    expect(+line2d([0, 0], [3, 4]).length().toFixed(9)).toBe(5);
  });

  test("refuses parallel lines and degenerate ones", () => {
    expect(() => line2d([0, 0], [1, 0]).meet(line2d([0, 1], [1, 1]))).toThrow(/parallel/);
    expect(() => line2d([1, 1], [1, 1])).toThrow(/distinct/);
  });

  test("reads y at x and x at y along a slope", () => {
    const slope = line2d([0, 0], [10, 5]);
    expect(slope.yAt(4)).toBe(2);
    expect(slope.xAt(2)).toBe(4);
  });
});

describe("hull", () => {
  test("is the anticlockwise convex outline with inside points dropped", () => {
    const outline = hull([[0, 0], [10, 0], [10, 10], [0, 10], [5, 5], [2, 3]]);
    expect(outline).toEqual([[0, 0], [10, 0], [10, 10], [0, 10]]);
    // Anticlockwise: the signed area is positive.
    let area = 0;
    for (let i = 0; i < outline.length; i++) {
      const [x1, y1] = outline[i], [x2, y2] = outline[(i + 1) % outline.length];
      area += x1 * y2 - x2 * y1;
    }
    expect(area).toBeGreaterThan(0);
  });

  test("a fan from a band's cross-section to a corner is convex by construction", () => {
    const fan = hull([[95.9, -79.1], [130.9, -43.3], [122.85, -124.05], [182.85, -129.05], [182.85, -29.05]]);
    expect(fan.length).toBe(5);
    expect(() => build(extrude(fan, 10))).not.toThrow();
  });

  test("refuses fewer than three distinct points, and collinear ones", () => {
    expect(() => hull([[0, 0], [1, 1]])).toThrow(/three distinct/);
    expect(() => hull([[0, 0], [1, 1], [2, 2]])).toThrow(/collinear/);
  });
});

describe("bodies", () => {
  test("an object of shapes becomes one bodies root over each body's subgraph", () => {
    const base = box(60, 40, 20).tag("base");
    const lid = box(60, 40, 3).at(0, 0, 21).tag("lid");
    const doc = build({ base, lid });
    const root = doc.nodes[doc.root];
    expect(root.op).toBe("bodies");
    const bodies = root.bodies as { name: string; child: number }[];
    expect(bodies.map((b) => b.name)).toEqual(["base", "lid"]);
    expect(doc.nodes[bodies[0].child].tag).toBe("base");
    expect(doc.nodes[bodies[1].child].tag).toBe("lid");
    // The root is the last node, after every body.
    expect(doc.root).toBe(doc.nodes.length - 1);
  });

  test("a shape shared between two bodies is still one node", () => {
    const bore = cylinder(3, 40);
    const doc = build({ left: box(20, 20, 20).cut(bore), right: box(20, 20, 20).at(30, 0, 0).cut(bore) });
    expect(doc.nodes.filter((n) => n.op === "cylinder")).toHaveLength(1);
  });

  test("one shape still builds the graph it always did", () => {
    const doc = build(box(1, 2, 3));
    expect(doc.nodes.some((n) => n.op === "bodies")).toBe(false);
    expect(doc.root).toBe(0);
  });

  test("refuses an array, an empty object, a non-shape body and an empty name, naming the fix", () => {
    expect(() => build([box(1, 1, 1)] as unknown as Record<string, Shape>)).toThrow(/return \{ left, right \}/);
    expect(() => build({})).toThrow(/return \{ base, lid \}/);
    expect(() => build({ a: box(1, 1, 1), b: 5 as unknown as Shape })).toThrow(/body "b" is not a shape \(it is a number\)/);
    expect(() => build({ " ": box(1, 1, 1) })).toThrow(/empty name/);
  });
});

/** A clamped B-spline evaluated by de Boor, independent of the code that drew it. */
function deBoor(poles: number[][], knots: number[], degree: number, u: number): number[] {
  const n = poles.length - 1;
  let k = degree;
  while (k < n && knots[k + 1] <= u) k++;
  const d = Array.from({ length: degree + 1 }, (_, j) => [...poles[j + k - degree]]);
  for (let r = 1; r <= degree; r++) {
    for (let j = degree; j >= r; j--) {
      const lo = knots[j + k - degree];
      const a = (u - lo) / (knots[j + 1 + k - r] - lo);
      d[j] = d[j].map((v, i) => (1 - a) * d[j - 1][i] + a * v);
    }
  }
  return d[degree];
}

type Drawn = { bspline: number[][]; knots: number[]; within: number; certified: boolean; check: number[][] };

/** The corners and drawn curves of an extruded outline's graph. */
function drawnOutline(outline: Parameters<typeof extrude>[0]) {
  const profile = build(extrude(outline, 1)).nodes[0].profile as (number[] | Drawn)[];
  const curves: { poles: number[][]; drawn: Drawn }[] = [];
  profile.forEach((entry, i) => {
    if (Array.isArray(entry) || !("within" in entry)) return;
    const before = profile[i - 1] as number[];
    const after = profile[(i + 1) % profile.length] as number[];
    curves.push({ poles: [before, ...entry.bspline, after], drawn: entry });
  });
  return { profile, curves };
}

/** The furthest a drawn curve strays from `truth`, sampled densely in its own parameter. */
function worstStray(poles: number[][], knots: number[], truth: (s: number) => number[], samples = 4000) {
  const end = knots[knots.length - 1];
  let worst = 0;
  for (let i = 0; i <= samples; i++) {
    const s = (end * i) / samples;
    const p = deBoor(poles, knots, 3, s);
    const q = truth(s);
    worst = Math.max(worst, Math.hypot(p[0] - q[0], p[1] - q[1]));
  }
  return worst;
}

describe("curve section entries", () => {
  const circle = (t: number): [number, number] => [20 * Math.cos(t), 20 * Math.sin(t)];

  test("a certified circle is within the bound it states everywhere, not only at its points", () => {
    const { profile, curves } = drawnOutline([
      { curve: circle, derivative: (t) => [-20 * Math.sin(t), 20 * Math.cos(t)], fourth: () => 20, from: 0, to: Math.PI * 2, tolerance: 0.001 },
    ]);
    // One closed curve: its start is the only corner.
    expect(profile).toHaveLength(2);
    const [{ poles, drawn }] = curves;
    expect(drawn.certified).toBe(true);
    expect(drawn.within).toBeLessThanOrEqual(0.001);
    // Sixteen pieces would be 0.00175 mm off; 32 of 2π/32 are
    // √2 · 20 · h⁴ / 384, plus the rounding allowance.
    const h = (Math.PI * 2) / 32;
    expect(drawn.within).toBeCloseTo((Math.SQRT2 * 20 * h ** 4) / 384 + 1e-9, 12);
    expect(drawn.knots).toHaveLength(2 * 32 + 6);
    const stray = worstStray(poles, drawn.knots, circle);
    expect(stray).toBeLessThanOrEqual(drawn.within);
    expect(stray).toBeGreaterThan(drawn.within / 4);
    expect(drawn.check).toHaveLength(3 * 32);
  });

  test("a bare function is drawn with an estimated bound, and a backwards range runs backwards", () => {
    const { profile, curves } = drawnOutline([[-10, 0], [10, 0], { curve: (t) => [10 * Math.cos(t), 10 * Math.sin(t)], from: 0, to: Math.PI, tolerance: 0.0001 }]);
    // [10, 0] is the curve's start and is merged with it; [-10, 0] is its end.
    expect(profile.filter(Array.isArray)).toHaveLength(2);
    const [{ poles, drawn }] = curves;
    expect(drawn.certified).toBe(false);
    expect(worstStray(poles, drawn.knots, (s) => [10 * Math.cos(s), 10 * Math.sin(s)])).toBeLessThanOrEqual(2 * drawn.within);
    const back = drawnOutline([[0, 0], { curve: circle, from: Math.PI / 2, to: 0, tolerance: 0.001 }]).curves[0];
    expect(back.poles[0][0]).toBeCloseTo(0, 12);
    expect(back.poles[back.poles.length - 1][0]).toBeCloseTo(20, 12);
  });

  test("a curve that cannot be certified as given is refused, naming which half is wrong", () => {
    const derivative = (t: number): [number, number] => [-20 * Math.sin(t), 20 * Math.cos(t)];
    const range = { from: 0, to: Math.PI, tolerance: 0.001 };
    expect(() => extrude([[0, 0], { curve: circle, fourth: () => 20, ...range }], 1)).toThrow(/beside its exact derivative/);
    expect(() => extrude([[0, 0], { curve: circle, derivative, fourth: () => 0.01, ...range }], 1)).toThrow(/fourth must be at least the length of the fourth derivative/);
    expect(() => extrude([[0, 0], { curve: circle, derivative: (t) => [-10 * Math.sin(t), 20 * Math.cos(t)], fourth: () => 20, ...range }], 1)).toThrow(/must be the exact derivative/);
    expect(() => extrude([[0, 0], { curve: (t) => [t, Math.sqrt(1 - t)], from: 0, to: 2, tolerance: 0.001 }], 1)).toThrow(/returned \[1\.0+\d*,"NaN"\]/);
    expect(() => extrude([[0, 0], { curve: circle, from: 0, to: 0, tolerance: 0.001 }], 1)).toThrow(/two different finite numbers/);
    expect(() => extrude([[0, 0], { curve: circle, from: 0, to: 1, tolerance: 0 }], 1)).toThrow(/at least 0.000001/);
  });

  test("a script cannot state a bound for a curve it did not draw from a function", () => {
    const claimed = { bspline: [[10, 5]], within: 0, certified: true, check: [[10, 5]] } as unknown as Extract<Parameters<typeof extrude>[0], unknown[]>[number];
    expect(() => extrude([[0, 0], [10, 0], claimed, [0, 10]], 1)).toThrow(/a script cannot state it/);
  });
});

describe("spurGearOutline", () => {
  const m = 2;
  const z = 20;
  const alpha = (20 * Math.PI) / 180;
  const base = ((m * z) / 2) * Math.cos(alpha);

  test("every flank is certified and lies on the involute of the base circle", () => {
    const { curves } = drawnOutline(spurGearOutline({ module: m, teeth: z, tolerance: 1e-4 }));
    expect(curves).toHaveLength(2 * z);
    const inv = (a: number) => Math.tan(a) - a;
    const half = Math.PI / (2 * z) + inv(alpha);
    const tip = Math.sqrt((22 / base) ** 2 - 1);
    for (const [i, { poles, drawn }] of curves.entries()) {
      expect(drawn.certified).toBe(true);
      expect(drawn.within).toBeLessThanOrEqual(1e-4);
      const centre = (2 * Math.PI * Math.floor(i / 2)) / z;
      // Rising flanks start on the base circle; falling ones start at the tip.
      const rising = i % 2 === 0;
      const truth = (s: number) => {
        const t = rising ? s : tip - s;
        const a = rising ? centre - half + t : centre + half - t;
        const sign = rising ? 1 : -1;
        return [base * (Math.cos(a) + sign * t * Math.sin(a)), base * (Math.sin(a) - sign * t * Math.cos(a))];
      };
      expect(worstStray(poles, drawn.knots, truth, 800)).toBeLessThanOrEqual(drawn.within);
      const radii = [poles[0], poles[poles.length - 1]].map((p) => Math.hypot(p[0], p[1]));
      expect(radii[rising ? 0 : 1]).toBeCloseTo(base, 9);
      expect(radii[rising ? 1 : 0]).toBeCloseTo(22, 9);
    }
  });

  test("refuses a gear a hob would undercut, naming the least shift, and teeth that come to a point", () => {
    expect(() => spurGearOutline({ module: 1, teeth: 17 })).toThrow(/1 − \(17 \/ 2\) · sin²\(20°\) = 0\.0057, and profileShift is 0.*does not draw the trochoid.*profileShift: 0\.006 or more, 18 or more teeth/);
    expect(() => spurGearOutline({ module: 1, teeth: 17, profileShift: 0.006 })).not.toThrow();
    expect(() => spurGearOutline({ module: 1, teeth: 12, profileShift: 0.29 })).toThrow(/= 0\.2981, and profileShift is 0\.29.*profileShift: 0\.299 or more, 13 or more teeth/);
    expect(() => spurGearOutline({ module: 1, teeth: 12, pressureAngle: 25 })).not.toThrow();
    expect(() => spurGearOutline({ module: 1, teeth: 11, pressureAngle: 25 })).toThrow(/a hob undercuts 11 teeth at 25°/);
    // A deeper root is cut by a deeper hob, which undercuts sooner.
    expect(() => spurGearOutline({ module: 1, teeth: 18, dedendum: 1.4 })).toThrow(/1\.15 \(dedendum \/ module − 0\.25\)/);
    expect(() => spurGearOutline({ module: 1, teeth: 20, addendum: 1.8 })).toThrow(/come to a point at radius 11\.5\d+ mm, inside the 11\.800 mm tip circle \(1\.5\d+ mm outside the reference circle\)/);
    expect(() => spurGearOutline({ module: 1, teeth: 8, profileShift: 1.2 })).toThrow(/come to a point/);
    expect(() => spurGearOutline({ module: 0, teeth: 20 })).toThrow(/module is the reference diameter/);
    expect(() => spurGearOutline({ module: 1, teeth: 20, profileShift: Number.NaN })).toThrow(/profileShift is the shift coefficient x/);
  });

  test("a profile shift moves tip and root out and thickens the tooth by 2 x m tan α at the reference circle", () => {
    const shift = 0.3;
    const teeth = 12;
    const pitch = (m * teeth) / 2;
    const rb = pitch * Math.cos(alpha);
    const { profile, curves } = drawnOutline(spurGearOutline({ module: m, teeth, profileShift: shift }));
    const radii = profile.filter((e): e is number[] => Array.isArray(e)).map((p) => Math.hypot(p[0], p[1]));
    expect(Math.min(...radii)).toBeCloseTo(pitch - m * (1.25 - shift), 9);
    expect(Math.max(...radii)).toBeCloseTo(pitch + m * (1 + shift), 9);
    // Tooth 0's rising flank crosses the reference circle at half the tooth's thickness below +X.
    const thickness = m * (Math.PI / 2 + 2 * shift * Math.tan(alpha));
    const inv = (a: number) => Math.tan(a) - a;
    const half = thickness / (2 * pitch) + inv(alpha);
    const { poles, drawn } = curves[0];
    expect(drawn.certified).toBe(true);
    const truth = (s: number) => [rb * (Math.cos(s - half) + s * Math.sin(s - half)), rb * (Math.sin(s - half) - s * Math.cos(s - half))];
    expect(worstStray(poles, drawn.knots, truth, 800)).toBeLessThanOrEqual(drawn.within);
    const atReference = truth(Math.tan(alpha));
    expect(Math.hypot(atReference[0], atReference[1])).toBeCloseTo(pitch, 12);
    expect(Math.atan2(atReference[1], atReference[0])).toBeCloseTo(-thickness / (2 * pitch), 12);
  });
});

describe("spurGearPair", () => {
  const inv = (a: number) => Math.tan(a) - a;
  const alpha = (20 * Math.PI) / 180;

  test("an unshifted pair sits at m (z1 + z2) / 2, and the second gear turns half a tooth only for an even count", () => {
    const even = spurGearPair({ module: 2, teeth: [20, 30] });
    expect(even.centres).toBeCloseTo(50, 12);
    expect(even.pressureAngle).toBeCloseTo(20, 10);
    expect(even.turn).toBeCloseTo(6, 12);
    expect(even.outlines).toHaveLength(2);
    expect(spurGearPair({ module: 2, teeth: [20, 31] }).turn).toBe(0);
    // Equal and opposite shifts keep the standard centre distance.
    expect(spurGearPair({ module: 2, teeth: [20, 30], profileShift: [0.4, -0.4] }).centres).toBeCloseTo(50, 10);
  });

  test("a shifted pair moves apart by the working pressure angle and keeps 0.25 m of tip clearance", () => {
    const pair = spurGearPair({ module: 2, teeth: [12, 30], profileShift: [0.3, 0] });
    const working = (pair.pressureAngle * Math.PI) / 180;
    expect(inv(working)).toBeCloseTo(inv(alpha) + (2 * Math.tan(alpha) * 0.3) / 42, 14);
    expect(pair.centres).toBeCloseTo((42 * Math.cos(alpha)) / Math.cos(working), 12);
    expect(pair.centres).toBeCloseTo(42.5719, 4);
    const radii = pair.outlines.map((outline) =>
      outline.filter((e): e is [number, number] => Array.isArray(e)).map((p) => Math.hypot(p[0], p[1])),
    );
    const tips = pair.outlines.map((outline) =>
      Math.max(...outline.map((e) => ("through" in (e as object) ? Math.hypot(...(e as { through: [number, number] }).through) : 0))),
    );
    const roots = radii.map((r) => Math.min(...r));
    expect(pair.centres - tips[0] - roots[1]).toBeCloseTo(0.5, 12);
    expect(pair.centres - tips[1] - roots[0]).toBeCloseTo(0.5, 12);
  });

  test("refuses a pair that would lose contact or jam, and passes an undercut refusal through", () => {
    expect(() => spurGearPair({ module: 2, teeth: [10, 10], profileShift: [1, 1] })).toThrow(/contact ratio of this pair is 0\.775, under 1/);
    expect(() => spurGearPair({ module: 2, teeth: [12, 30] })).toThrow(/spurGearPair's 12-tooth gear: a hob undercuts 12 teeth/);
    expect(() => spurGearPair({ module: 1, teeth: [8, 40], profileShift: [0.3, -1], pressureAngle: 25 })).toThrow(
      /the 40-tooth gear's tip reaches the 8-tooth gear below its base circle along the line of action.*Shift the 8-tooth gear out further/,
    );
    expect(() => spurGearPair({ module: 1, teeth: [200, 200], profileShift: [-5, -5] })).toThrow(/meet at no centre distance: x1 \+ x2 must be more than .* = -8\.1\d+/);
    expect(() => spurGearPair({ module: 2, teeth: [12, 30], profileShift: [0.3] as unknown as [number, number] })).toThrow(/profileShift is \[first, second\]/);
    expect(() => spurGearPair({ module: 2, teeth: 12 as unknown as [number, number] })).toThrow(/teeth is \[first, second\]/);
  });
});

describe("selector arguments", () => {
  const part = box(10, 10, 10);
  // Scripts are plain JavaScript: a missing or wrong argument gets past no type checker.
  const loose = part as unknown as Record<string, (...args: unknown[]) => unknown>;

  function refusal(run: () => unknown): Error {
    try {
      run();
    } catch (e) {
      expect(e).not.toBeInstanceOf(TypeError);
      return e as Error;
    }
    throw new Error("expected a refusal");
  }

  /** Each call a refusal tells the script to write, run on the part it refused. */
  function namedFixesBuild(message: string) {
    const fixes = [...message.matchAll(/\.(?:edges|vertices|fillet|chamfer)\([^()]*\)/g)].map((m) => m[0]);
    expect(fixes).toHaveLength(2);
    for (const fix of fixes) {
      const made = new Function("part", `return part${fix};`)(part) as Shape | { fillet(radius: number): Shape };
      build(made instanceof Shape ? made : made.fillet(1));
    }
  }

  test("edges() with no selector is refused, not read as every edge, and names selectors that work", () => {
    const { message } = refusal(() => loose.edges());
    expect(message).toBe(
      'edges() needs a selector; leaving it out does not select every edge. Write .edges(">Z") for the edges furthest in +Z, or .edges({ dihedral: "convex" }) for every outside edge.',
    );
    namedFixesBuild(message);
  });

  test("a treatment with no selector names the second argument, at the size the script gave", () => {
    const fillet = refusal(() => loose.fillet(2)).message;
    expect(fillet).toBe(
      'fillet(2) needs a selector; leaving it out does not select every edge. Write .fillet(2, ">Z") for the edges furthest in +Z, or .fillet(2, { dihedral: "convex" }) for every outside edge.',
    );
    namedFixesBuild(fillet);
    const chamfer = refusal(() => loose.chamfer(1)).message;
    expect(chamfer).toContain('Write .chamfer(1, ">Z")');
    namedFixesBuild(chamfer);
    expect(refusal(() => loose.fillet()).message).toContain('.fillet(radius, { dihedral: "convex" })');
  });

  test("vertices() with no selector is refused and points at the corner and edge forms", () => {
    const { message } = refusal(() => loose.vertices());
    expect(message).toBe(
      'vertices() needs a selector; leaving it out does not select every corner. Write .vertices(">X and >Y and >Z") for the corner furthest in +X, +Y and +Z, or .edges({ dihedral: "convex" }) for every outside edge.',
    );
    namedFixesBuild(message);
  });

  test("a value that is not a selector is named, not read as an empty query", () => {
    const values: [unknown, string][] = [
      [null, "null"],
      [5, "5"],
      [[">Z"], "an array"],
      [box(1, 1, 1), "a shape"],
      [() => ">Z", "a function"],
    ];
    for (const [value, named] of values) {
      expect(refusal(() => loose.edges(value)).message).toStartWith(`edges() takes a selector, not ${named}. Write .edges(">Z")`);
      expect(refusal(() => loose.vertices(value)).message).toStartWith(`vertices() takes a selector, not ${named}. Write .vertices(`);
    }
    expect(refusal(() => loose.chamfer(1, null)).message).toStartWith("chamfer(1) takes a selector, not null.");
  });

  test("a query key the language does not have is refused with where it goes, and the fix builds", () => {
    expect(refusal(() => loose.edges({ at: { z: "max" }, faceNormal: "+z" })).message).toBe(
      'an edge query has no key "faceNormal" (write facing: "+z" instead). Its keys are generatedBy, curve, role, facing, adjacentTo, at, band, nearest, in, dihedral, parallel, longerThan, on, between, any and not.',
    );
    build(part.edges({ at: { z: "max" }, adjacentTo: { faceNormal: "+z" } }).fillet(1));

    expect(refusal(() => loose.fillet(1, { at: { z: "max" }, count: 4 })).message).toStartWith(
      'an edge query has no key "count" (write .expect({ count: 4 }) on the selection instead).',
    );
    build(part.edges({ at: { z: "max" } }).expect({ count: 4 }).fillet(1));

    expect(refusal(() => loose.vertices({ at: { z: "max" }, dihedral: "convex" })).message).toBe(
      'a vertex query has no key "dihedral". Its keys are at, band, nearest, in, any and not.',
    );
  });

  test("a key the empty-query check would have blamed is named instead", () => {
    expect(refusal(() => loose.edges({ direction: ">Z" })).message).toStartWith('an edge query has no key "direction".');
  });

  test("at, adjacentTo and curve take only the values the kernel reads", () => {
    expect(refusal(() => loose.edges({ at: { z: "top" } })).message).toBe('at.z must be "min" or "max", not "top".');
    expect(refusal(() => loose.vertices({ at: { w: "max" } })).message).toStartWith('at has no key "w".');
    expect(refusal(() => loose.edges({ adjacentTo: { faceNormal: "+Z" } })).message).toEndWith('not "+Z" (write "+z" instead).');
    expect(refusal(() => loose.edges({ curve: "arc" })).message).toBe('curve must be "line", "circle" or "spline", not "arc"');
    build(part.edges({ at: { x: undefined, z: "min" }, curve: "line" }).chamfer(1));
  });
});

/**
 * A part runs inside a block of its own (`__parcadPartBody`), so its `const
 * clearance` shadows parcad's instead of failing to parse. Reading parcad's
 * above the part's own is a ReferenceError the engine words without a name,
 * and the explanation names the declaration that hides it.
 */
describe("a script that declares one of parcad's names", () => {
  const names = Object.keys(everything);
  const run = (source: string) =>
    new Function(...names, __parcadPartBody(source))(...names.map((n) => (everything as Record<string, unknown>)[n]));

  test("builds, its own name hiding parcad's", () => {
    expect(run("const clearance = 0.6;\nreturn clearance;")).toBe(0.6);
    expect(run("let hull = 2, box = 3;\nreturn hull + box;")).toBe(5);
    expect(run("class Shape {}\nreturn new Shape() instanceof Shape;")).toBe(true);
    // The closing brace sits on a line of its own, so a last line that is a comment cannot swallow it.
    expect(run("return 7; // a comment that ends the source")).toBe(7);
  });

  test("keeps its own line numbers: the block opens on a line of its own", () => {
    expect(__parcadPartBody("return 1;").split("\n")).toEqual(["{", "return 1;", "}"]);
  });

  test("reading parcad's name above its own declaration names the declaration", () => {
    let thrown: unknown;
    try {
      run('const clearance = clearance("M5");\nreturn clearance;');
    } catch (e) {
      thrown = e;
    }
    expect(thrown).toBeInstanceOf(ReferenceError);
    expect(__parcadShadowedBuiltins('const clearance = clearance("M5");\nreturn clearance;', names)).toEqual(["clearance"]);
    const message = __parcadShadowedBuiltinMessage(["clearance"], (thrown as Error).message);
    expect(message).toContain("This script declares its own `clearance`, which hides parcad's for the whole script");
    expect(__parcadShadowedBuiltinMessage(["box", "hull"], "x")).toContain("its own `box` and `hull`");
  });

  test("a function declaration or a name parcad does not have is not a shadow", () => {
    expect(__parcadShadowedBuiltins("function torus() {}\nreturn sphere(1);", names)).toEqual([]);
    expect(__parcadShadowedBuiltins("const closest = 0.6;\nreturn box(1, 1, 1);", names)).toEqual([]);
  });
});

/**
 * `checks: [...]` as a statement is a labelled expression: legal, evaluated,
 * discarded. A Haiku 5.5 field run wrote it that way before `return part;`
 * and the host built the part with no checks and said nothing.
 */
describe("a script that writes checks: as a statement of its own", () => {
  /** The underlined range, as `~` under the source. */
  const underline = (source: string) =>
    __parcadLabelledPartKeys(source).map(({ from, to }) => " ".repeat(from) + "~".repeat(to - from));

  test("is refused at the label, with the fix", () => {
    const source = "const part = box(10, 10, 10);\nchecks: [{ size: { is: [10, 10, 10] } }];\nreturn part;";
    const [label, ...rest] = __parcadLabelledPartKeys(source);
    expect(rest).toEqual([]);
    expect(source.slice(label.from, label.to)).toBe("checks");
    expect(label.message).toBe(
      "`checks:` at line 2 is a JavaScript label, so what follows it is built and thrown away and the part has no checks. " +
        "Put it in the returned object: return { bodies: { part }, checks: [...] }",
    );
  });

  test("is found wherever a statement may stand, and once per label", () => {
    expect(underline("if (true) checks: [1];\nreturn box(1, 1, 1);")).toEqual([
      //            if (true) checks: [1];
      "          ~~~~~~",
    ]);
    expect(underline("checks: [\n  { size: { is: [1, 1, 1] } },\n]\nreturn box(1, 1, 1);")).toEqual(["~~~~~~"]);
    expect(underline("checks: [1];\nchecks: [2];\nreturn box(1, 1, 1);")).toEqual(["~~~~~~", "             ~~~~~~"]);
    // The decoy in the string is not the one renamed away.
    expect(underline('const s = "checks";\nchecks: [1];\nreturn box(1, 1, 1);')).toEqual(["                    ~~~~~~"]);
  });

  test("leaves a key, a word and a label of another function alone", () => {
    for (const source of [
      "return {\n  part: box(1, 1, 1),\n  checks: [\n    { size: { is: [1, 1, 1] } },\n  ],\n};",
      "const spec = { inner: { checks: [1] }, checks: 2 };\nreturn { part: box(1, 1, 1), checks: [] };",
      'const s = "checks: [1]";\nreturn box(1, 1, 1);',
      "// checks: [1]\n/* checks:\n [2] */\nreturn box(1, 1, 1);",
      "const t = `checks: ${1}`;\nreturn box(1, 1, 1);",
      "const r = /checks:/;\nreturn box(1, 1, 1);",
      "const a = true ? checks : 2;\nreturn box(1, 1, 1);",
      "switch (1) { case checks: break; }\nreturn box(1, 1, 1);",
      "function f() {\n  checks: [1];\n}\nreturn box(1, 1, 1);",
    ]) {
      expect(__parcadLabelledPartKeys(source)).toEqual([]);
    }
  });

  test("says nothing about a script with a fault of its own", () => {
    expect(__parcadLabelledPartKeys("checks: [1];\nreturn box(1, 1, 1;")).toEqual([]);
  });

  test("the object form builds the checks it writes", () => {
    const doc = build({ part: box(1, 1, 1), checks: [{ size: { is: [1, 1, 1] } }] });
    expect(doc.checks).toEqual([{ size: { is: [1, 1, 1] } }]);
  });
});

/**
 * `.rotate(0, 0, 45)` is the OpenSCAD form and the likeliest wrong call on
 * this surface. It used to build a graph whose axis was the number 0, which
 * the kernel refused with a type error blaming the host's version
 * (docs/COIN_HOLDER_REVIEW.md, L3). The DSL refuses at the call and names the
 * form.
 */
describe("a transform given the wrong arguments", () => {
  test("rotate refuses three angles and names the form", () => {
    expect(() => (box(1, 1, 1).rotate as (...a: unknown[]) => Shape)(0, 0, 45)).toThrow(
      'rotate takes one axis and one angle in degrees: .rotate("z", 45), .rotate({ x: 0, y: 1, z: 1 }, 30) for a diagonal axis, or .rotate("x", 110, { at: [0, 30, 20] }) about an axis through a point. Got .rotate(0, 0, 45). Three angles is the OpenSCAD form; here it is three calls: .rotate("x", a).rotate("y", b).rotate("z", c).',
    );
    expect(() => box(1, 1, 1).rotate("z", Number.NaN)).toThrow("Got .rotate(\"z\", NaN).");
    expect(() => box(1, 1, 1).rotate({ x: 0, y: 0, z: 0 }, 10)).toThrow("Got .rotate({\"x\":0,\"y\":0,\"z\":0}, 10).");
    expect(() => box(1, 1, 1).rotate("w" as never, 10)).toThrow('Got .rotate("w", 10).');
    expect(build(box(1, 1, 1).rotate({ x: 0, y: 1, z: 1 }, 30)).nodes.at(-1)).toMatchObject({ op: "rotate", degrees: 30 });
  });

  test("mirror, scale and translate refuse the OpenSCAD forms too", () => {
    expect(() => (box(1, 1, 1).mirror as (...a: unknown[]) => Shape)(1, 0, 0)).toThrow(
      "Got .mirror(1, 0, 0). A vector of flags is the OpenSCAD form; here it is one axis name, or one normal.",
    );
    expect(() => box(1, 1, 1).scale(2, 0, 1)).toThrow("Got .scale(2, 0, 1). An array of factors is the OpenSCAD form");
    // A negative factor is the kernel's to refuse, naming mirror(): eval/cases/refuse-negative-scale.
    expect(build(box(1, 1, 1).scale(1, 2, -1)).nodes.at(-1)).toMatchObject({ op: "scale" });
    expect(() => box(1, 1, 1).scale([2, 1, 1] as never)).toThrow("Got .scale([2,1,1], [2,1,1], [2,1,1]).");
    expect(() => box(1, 1, 1).at(Number.NaN, 0, 0)).toThrow("Got .at(NaN, 0, 0)");
    expect(() => box(1, 1, 1).at([1, 2, 3] as never, 0)).toThrow("Got .at([1,2,3], 0, 0)");
    expect(build(box(1, 1, 1).mirror({ x: 1, y: 1, z: 0 }).scale(2)).nodes.length).toBe(3);
  });
});

/**
 * An argument left out leaves its field off the graph, which the host read as
 * a graph from another version and answered with advice to upgrade parcad; a
 * zero or negative size aborted the kernel instead of being refused. The DSL
 * refuses both at the call, and the kernel refuses the size for a graph that
 * did not come through here.
 */
describe("a primitive given the wrong sizes", () => {
  const call = (make: unknown, ...sizes: unknown[]) => () => (make as (...a: unknown[]) => Shape)(...sizes);

  test("an argument left out is named, not blamed on the host's version", () => {
    expect(call(box, 10, 10)).toThrow(
      "box takes three full sizes in mm: box(x, y, z). Got box(10, 10, undefined): undefined is an argument left out, or a name that was never set.",
    );
    expect(call(sphere)).toThrow("sphere takes one radius in mm, above zero: sphere(r). Got sphere(undefined): undefined is");
    expect(call(cylinder, 5)).toThrow("cylinder(r, h). Got cylinder(5, undefined): undefined is");
    const solid = box(10, 10, 10);
    expect(() => (solid.shell as (...a: unknown[]) => Shape)()).toThrow(
      "shell takes the wall thickness in mm, above zero: .shell(1.2). Got .shell(undefined): undefined is",
    );
    expect(() => (solid.offset as (...a: unknown[]) => Shape)()).toThrow(".offset(0.5). Got .offset(undefined): undefined is");
  });

  test("a size that is no number is quoted back with what usually wrote it", () => {
    expect(call(box, [10, 20, 30])).toThrow("Got box([10,20,30], undefined, undefined): each is one plain number, and an array");
    expect(call(cylinder, { r: 5, h: 10 }, 10)).toThrow('Got cylinder({"r":5,"h":10}, 10): each is one plain number, and an array or an object of sizes is the OpenSCAD form.');
    expect(call(sphere, "5")).toThrow('Got sphere("5"): each is one plain number');
    expect(call(box, Number.NaN, 1, 1)).toThrow("Got box(NaN, 1, 1): NaN is usually arithmetic on a name that is undefined.");
    expect(call(sphere, Infinity)).toThrow("Got sphere(Infinity): a size is a finite number.");
  });

  test("a size the kernel cannot build from is refused before it gets there", () => {
    expect(call(box, 10, 10, 0)).toThrow("Got box(10, 10, 0): a size of zero makes no solid, and a plate is a box with a small thickness.");
    expect(call(cylinder, 5, 0)).toThrow("Got cylinder(5, 0): a size of zero or less makes no solid.");
    expect(call(cylinder, -2, 10)).toThrow("Got cylinder(-2, 10): a size of zero or less makes no solid.");
    expect(call(sphere, 0)).toThrow("Got sphere(0): a size of zero or less makes no solid.");
    expect(() => box(10, 10, 10).shell(0)).toThrow("Got .shell(0): a size of zero or less makes no solid.");
    // A negative offset shrinks, and a negative box size is a box all the same.
    expect(build(box(10, 10, 10).offset(-1)).nodes.at(-1)).toMatchObject({ op: "offset", distance: -1 });
    expect(build(box(-5, 10, 10)).nodes.at(-1)).toMatchObject({ op: "cuboid" });
  });
});

/**
 * `.expect({ count })` was in 0 of 45 scripts of one session, because nothing
 * told it n. The count is now in every reply, and a range lets an expectation
 * be written before it is known.
 */
describe("an edge expectation", () => {
  test("takes an exact count or a range, and refuses what cannot hold", () => {
    const edges = () => box(40, 20, 10).edges("|Z");
    expect(build(edges().expect({ count: 4 }).fillet(1)).nodes.at(-1)).toMatchObject({ expect: { count: 4 } });
    expect(build(edges().expect({ atLeast: 1 }).fillet(1)).nodes.at(-1)).toMatchObject({ expect: { atLeast: 1 } });
    expect(build(edges().expect({ atLeast: 2, atMost: 8 }).fillet(1)).nodes.at(-1)).toMatchObject({
      expect: { atLeast: 2, atMost: 8 },
    });
    expect(() => edges().expect({} as never)).toThrow("expect takes { count: n }");
    expect(() => edges().expect({ count: 0 })).toThrow("can never hold");
    expect(() => edges().expect({ atLeast: 5, atMost: 2 })).toThrow("atLeast 5 is above atMost 2");
    expect(() => edges().expect({ count: 1.5 })).toThrow("whole number");
    expect(() => edges().expect(4 as never)).toThrow("Got 4.");
  });

  test("a range is stamped as a feature an older host cannot read", () => {
    const ranged = build(box(1, 1, 1).edges("|Z").expect({ atLeast: 1 }).fillet(0.1));
    expect(ranged.requires?.map((r) => r.feature)).toContain("expect-range");
    const exact = build(box(1, 1, 1).edges("|Z").expect({ count: 4 }).fillet(0.1));
    expect(exact.requires?.map((r) => r.feature) ?? []).not.toContain("expect-range");
  });
});

/**
 * Five of 72 head-to-head trials, all Opus or Sonnet, wrote the count after
 * the treatment, where the reply reports it — and got "expect is not a
 * function", the one error in the run that named no fix.
 */
describe("an expectation written after its treatment", () => {
  const before = (treat: (s: Shape) => Shape) => build(treat(box(40, 20, 10))).nodes.at(-1);

  test("is the graph the selection's expectation writes", () => {
    const selected = before((s) => s.edges("|Z").expect({ count: 4 }).fillet(2));
    expect(before((s) => s.fillet(2, "|Z").expect({ count: 4 }))).toEqual(selected!);
    expect(before((s) => s.edges("|Z").fillet(2).expect({ count: 4 }))).toEqual(selected!);
    expect(before((s) => s.edges("|Z").chamfer(1).expect({ atLeast: 1 }))).toMatchObject({ op: "chamfer", expect: { atLeast: 1 } });
    expect(before((s) => s.vertices(">X and >Y and >Z").fillet(1).expect({ count: 1 }))).toMatchObject({
      op: "fillet",
      vertices: ">X and >Y and >Z",
      expect: { count: 1 },
    });
  });

  test("checks the last treatment and keeps what was set on it", () => {
    const doc = build(
      box(40, 20, 10).fillet(2, "|Z").fillet(1, ">Z").tag("top").material({ color: "#c33" }).expect({ count: 4 }),
    );
    expect(doc.nodes.at(-1)).toMatchObject({ op: "fillet", radius: 1, expect: { count: 4 }, tag: "top", material: { color: "#cc3333" } });
    expect(doc.nodes.at(-2)).toMatchObject({ op: "fillet", radius: 2 });
    expect(doc.nodes.at(-2)?.expect).toBeUndefined();
  });

  test("is refused anywhere else, naming the order that works", () => {
    expect(() => box(40, 20, 10).at(0, 0, 5).expect({ count: 4 })).toThrow(
      'expect({"count":4}) counts the edges of a fillet or chamfer, and this shape is neither. ' +
        'Write it on the selection, before the treatment: .edges(selector).expect({"count":4}).fillet(radius)',
    );
    expect(() => box(40, 20, 10).edges("|Z").expect({ count: 4 }).fillet(2).expect({ count: 4 })).toThrow(
      'this fillet already expects {"count":4}, written before it; keep one of the two expectations.',
    );
    expect(() => box(40, 20, 10).fillet(2, "|Z").expect({ count: 0 })).toThrow("can never hold");
  });
});

describe("importPart", () => {
  const api = everything as unknown as Record<string, unknown>;
  const names = Object.keys(api);
  const run = (source: string, parts: Record<string, string>) => {
    everything.__parcadTakeNotes();
    everything.__parcadReadPartsWith((name) => {
      if (!(name in parts)) throw new Error(`no part ${name}`);
      return parts[name];
    }, api);
    const result = new Function(...names, source)(...names.map((n) => api[n]));
    return build(result);
  };
  const spacer = 'const p = partParams({ od: 8, height: 10 });\nreturn cylinder(p.od / 2, p.height);';

  test("a part run on its own gets its defaults, frozen", () => {
    const doc = run('const p = partParams({ height: 10 });\nif (!Object.isFrozen(p)) throw new Error("open");\nreturn box(1, 1, p.height);', {});
    expect(doc.nodes[0]).toMatchObject({ op: "cuboid", size: { z: 10 } });
  });

  test("an imported part's brief stays its own", () => {
    const doc = run('return importPart("spacer");', {
      spacer: `brief({ envelope: [9, 9, 9] });\n${spacer}`,
    });
    expect((doc as { brief?: unknown }).brief).toBeUndefined();
    const own = run('brief({ envelope: [50, 50, 50] });\nreturn importPart("spacer");', {
      spacer: `brief({ envelope: [9, 9, 9] });\n${spacer}`,
    });
    expect((own as { brief?: { envelope: number[] } }).brief?.envelope).toEqual([50, 50, 50]);
  });

  test("a brief carries the user's reason a pair stands unmirrored, and only as words", () => {
    const doc = run('brief({ asymmetric: "the left screw clears the cable" });\nreturn box(1, 1, 1);', {});
    expect((doc as { brief?: { asymmetric?: string } }).brief?.asymmetric).toBe("the left screw clears the cable");
    expect((doc as { requires?: { feature: string }[] }).requires?.map((r) => r.feature)).toContain("stated-asymmetry");
    expect(() => run("brief({ asymmetric: true });\nreturn box(1, 1, 1);", {})).toThrow(
      "brief.asymmetric is the user's reason an unmirrored pair is meant, in words; got true",
    );
  });

  test("a treatment inside an import has no line in the importer's source", () => {
    const treatments: everything.TreatmentSource[] = [];
    everything.__parcadReadPartsWith(() => 'return box(10, 10, 10).edges(">Z").fillet(1);', api);
    everything.__parcadTreatmentSource({ line: 1, column: 1, method: "fillet" }, () =>
      build(everything.importPart("rounded"), treatments),
    );
    expect(treatments.length).toBe(1);
    expect(treatments[0].source).toBeUndefined();
  });

  test("partParams twice in one part is refused", () => {
    expect(() => run("partParams({ a: 1 });\npartParams({ b: 2 });\nreturn box(1, 1, 1);", {})).toThrow("once per part");
  });
});

describe("a boolean's arguments", () => {
  test("a selection passed to union names what union takes, and how to treat the edges", () => {
    const base = box(20, 20, 4);
    // @ts-expect-error a selection is not a shape, which is the mistake under test
    expect(() => base.union(base.edges(">Z"))).toThrow(/take shapes .* an edge selection, not a shape.*\.edges\(…\)\.fillet\(r\)/);
    // @ts-expect-error likewise for a number
    expect(() => base.cut(3)).toThrow("one argument is 3");
    expect(() => base.union(box(5, 5, 10), { blend: 1 })).not.toThrow();
  });
});

/**
 * Twelve of seventeen agents finishing somebody else's part met something the
 * language could not say, and the costliest was a bed-side relief wider than
 * it is tall: a second profile in place of one treatment.
 */
describe("a chamfer with unequal legs", () => {
  const last = (shape: Shape) => build(shape).nodes.at(-1);
  const block = box(40, 30, 10);

  test("carries its legs on the node, and one distance writes the node it always did", () => {
    expect(last(block.edges("<Z").chamfer(1))).toEqual({ op: "chamfer", child: 0, distance: 1, selector: "<Z" });
    expect(last(block.edges("<Z").chamfer(1.2, { face: "-z", other: 0.4 }))).toEqual({
      op: "chamfer",
      child: 0,
      distance: 1.2,
      selector: "<Z",
      unequal: { face: "-z", other: 0.4 },
    });
    expect(last(block.edges("<Z").chamfer(1.2, { face: { on: "lip" }, angle: 30 }))).toMatchObject({
      unequal: { face: { on: "lip" }, angle: 30 },
    });
    expect(last(block.edges("<Z").chamfer(1, { corner: "chamfer" }))).toMatchObject({ recipe: { corner: "chamfer" } });
  });

  test("is the same node written on the shape, options last, and takes an expectation after it", () => {
    const selected = last(block.edges("<Z").expect({ count: 4 }).chamfer(1.2, { face: "-z", other: 0.4 }));
    expect(last(block.chamfer(1.2, "<Z", { face: "-z", other: 0.4 }).expect({ count: 4 }))).toEqual(selected!);
    expect(last(block.chamfer("<Z", 1.2, { count: 4 }, { face: "-z", other: 0.4 }))).toEqual(selected!);
  });

  test("refuses a half-written pair of legs with the call that writes one", () => {
    const refused = (options: object) => {
      try {
        block.edges("<Z").chamfer(1.2, options as never);
      } catch (error) {
        return (error as Error).message;
      }
      return "";
    };
    expect(refused({ other: 0.4 })).toContain('needs face: which of each edge\'s two faces the distance lies on');
    expect(refused({ other: 0.4 })).toContain('chamfer(1.2, { face: "-z", other: 0.4 })');
    expect(refused({ face: "-z" })).toContain("other in mm, or angle in degrees");
    expect(refused({ face: "-Z", other: 0.4 })).toContain('(write "-z" instead)');
    expect(refused({ face: "bottom", other: 0.4 })).toContain("or { on: tag } for a tagged face");
    expect(refused({ face: "-z", other: 0.4, angle: 30 })).toContain("other or angle, not both");
    expect(refused({ face: "-z", other: 0 })).toContain("above zero");
    expect(refused({ face: "-z", angle: 180 })).toContain("below the turn between the edge's two faces");
    expect(refused({ face: "-z", second: 0.4 })).toContain('no key "second"');
  });
});

/**
 * Sonnet wrote `.fillet(">Z", 2)` in two trials of the competitor bench, and
 * the bench's author once: a number and a selector say which is which, so the
 * order costs no round trip.
 */
describe("a treatment given its selector first", () => {
  test("is the same treatment as the size first", () => {
    const plate = everything.box(20, 20, 4);
    expect(everything.build(plate.fillet(">Z", 1))).toEqual(everything.build(plate.fillet(1, ">Z")));
    expect(everything.build(plate.chamfer({ dihedral: "convex" }, 0.5))).toEqual(everything.build(plate.chamfer(0.5, { dihedral: "convex" })));
  });
});
