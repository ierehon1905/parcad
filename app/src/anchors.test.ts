import { describe, expect, test } from "bun:test";
import * as dsl from "./dsl";
import { box, cylinder, extrude, Frame, frame, grid, intersect, repeat, union } from "./dsl";

type V = [number, number, number];

/** Every component within 1e-9 mm (or of a unit vector). */
function near(actual: V, expected: V) {
  actual.forEach((v, i) => expect(v).toBeCloseTo(expected[i], 9));
}

function frameIs(f: Frame, origin: V, x: V, y: V, z: V) {
  near(f.origin, origin);
  near(f.x, x);
  near(f.y, y);
  near(f.z, z);
}

/** A 21 × 51 × 1 board on the bed, a 9 × 7 × 3.2 socket flush with its front edge, the socket's mouth named. */
function devBoard() {
  const pcb = box(21, 51, 1).in(frame(), "bottom");
  const usb = box(9, 7, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
  return union(pcb, usb).anchor("usb", usb.face("-y"));
}

// The mouth's frame as declared: the socket's front face, out along -Y, x right seen from outside, y up.
const MOUTH: V = [0, -25.5, 2.6];

describe("an anchor as declared", () => {
  test("reads back where it was declared: the face's frame, in world mm", () => {
    frameIs(devBoard().anchor("usb"), MOUTH, [1, 0, 0], [0, 0, 1], [0, -1, 0]);
  });

  test("declaring changes the shape in place and returns it", () => {
    const pcb = box(10, 10, 1);
    expect(pcb.anchor("corner", frame(5, 5, 0.5))).toBe(pcb);
    frameIs(pcb.anchor("corner"), [5, 5, 0.5], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  });

  test("a frame of the script's own, tilted and turned, keeps every axis", () => {
    const f = frame(3, 4, 5).tilt(30, "+y").turn(15);
    const b = box(10, 10, 10).anchor("eye", f);
    frameIs(b.anchor("eye"), f.origin, f.x, f.y, f.z);
  });

  test("declared on a shape already moved, it is held in the shape's own coordinates", () => {
    const turned = box(10, 10, 10).rotate("z", 30).at(7, 0, 0);
    const f = frame(9, 2, 5).tilt(20, "-x");
    turned.anchor("a", f);
    frameIs(turned.anchor("a"), f.origin, f.x, f.y, f.z);
    // Moved back the way it came, the anchor goes with it: the turn undone, then the shift.
    const back = turned.at(-7, 0, 0).rotate("z", -30);
    const c = Math.cos((-30 * Math.PI) / 180);
    const s = Math.sin((-30 * Math.PI) / 180);
    const turnBack = (p: V): V => [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]];
    frameIs(back.anchor("a"), turnBack([2, 2, 5]), turnBack(f.x), turnBack(f.y), turnBack(f.z));
  });
});

describe("the carry table", () => {
  test("at, rotate and in move it with the shape", () => {
    const b = devBoard();
    frameIs(b.at(10, 20, 30).anchor("usb"), [10, -5.5, 32.6], [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    // A quarter turn about z takes (x, y) to (-y, x).
    frameIs(b.rotate("z", 90).anchor("usb"), [25.5, 0, 2.6], [0, 1, 0], [0, 0, 1], [1, 0, 0]);
    // In a frame 40 up, turned 90° about its z: the board's X along the frame's x, now world +Y.
    frameIs(b.in(frame(0, 0, 40).turn(90)).anchor("usb"), [25.5, 0, 42.6], [0, 1, 0], [0, 0, 1], [1, 0, 0]);
  });

  test("mirror reflects it, and its y is z × x, as a mirrored shape's frame() is", () => {
    // Across the YZ plane: the mouth stays on x = 0, its x reverses, z still out of the mouth.
    const m = devBoard().at(10, 0, 0).mirror("x");
    frameIs(m.anchor("usb"), [-10, -25.5, 2.6], [-1, 0, 0], [0, 0, -1], [0, -1, 0]);
  });

  test("a uniform scale moves its origin and keeps its axes unit", () => {
    frameIs(devBoard().scale(2).anchor("usb"), [0, -51, 5.2], [1, 0, 0], [0, 0, 1], [0, -1, 0]);
  });

  test("a scale with unequal factors keeps a square anchor, and refuses one it skews", () => {
    frameIs(devBoard().scale(2, 1, 0.5).anchor("usb"), [0, -25.5, 1.3], [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    const leaning = box(10, 10, 10).anchor("lean", frame().tilt(30, "+x"));
    expect(() => leaning.scale(2, 1, 1).anchor("lean")).toThrow('anchor "lean" was stretched by a scale with unequal factors');
  });

  test("a cut keeps its base's anchors, never a cutter's", () => {
    const b = devBoard();
    frameIs(b.cut(cylinder(1, 5).at(5, 20, 0)).anchor("usb"), MOUTH, [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    frameIs(b.cut(cylinder(1, 5).at(5, 20, 0), { blend: 0.2 }).anchor("usb"), MOUTH, [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    expect(() => box(60, 60, 10).cut(b).anchor("usb")).toThrow("a cut keeps its base's anchors, never a cutter's");
  });

  test("fillet, chamfer, expect, shell, offset, thicken and the print tricks keep them", () => {
    const b = devBoard();
    const kept = [
      b.fillet(0.2, "|Z"),
      b.fillet(0.2, "|Z").expect({ count: 8 }),
      b.edges(">Z").chamfer(0.2),
      b.shell(0.4),
      b.teardropHoles(),
      b.bridgeHoles(),
    ];
    for (const shape of kept) frameIs(shape.anchor("usb"), MOUTH, [1, 0, 0], [0, 0, 1], [0, -1, 0]);
  });

  test("a union merges every part's anchors by name", () => {
    const left = box(10, 10, 2).at(-20, 0, 1).anchor("left", frame(-20, 0, 2));
    const right = box(10, 10, 2).at(20, 0, 1).anchor("right", frame(20, 0, 2));
    const both = union(left, right, { blend: 0.5 });
    expect(Object.keys(both.anchors()).sort()).toEqual(["left", "right"]);
    frameIs(union(left, right).at(0, 0, 5).anchor("right"), [20, 0, 7], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    frameIs(intersect(left, box(100, 100, 100)).anchor("left"), [-20, 0, 2], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  });

  test("a name on four standoffs is kept and refused when read, naming each copy", () => {
    const post = cylinder(2.5, 6).at(0, 0, 3);
    const standoffs = union(...grid(2, 2, 40, 30).map(([x, y]) => post.at(x, y).anchor("top", frame(x, y, 6))));
    expect(() => standoffs.anchor("top")).toThrow(
      '"top" is an anchor of 4 of the shapes this one is made of, at [-20, -15, 6], [-20, 15, 6], [20, -15, 6], [20, 15, 6]',
    );
    // Listed by anchors(), refused only when its value is read.
    const all = standoffs.anchors();
    expect(Object.keys(all)).toEqual(["top"]);
    expect(() => Object.values(all)).toThrow("which one is meant is not known");
    // The same name declared on the union settles which is meant.
    frameIs(standoffs.anchor("top", frame(20, 15, 6)).anchor("top"), [20, 15, 6], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  });

  test("repeat numbers each copy's anchors in the order of its points", () => {
    const post = cylinder(2.5, 6).at(0, 0, 3).anchor("top", frame(0, 0, 6));
    const posts = repeat(post, [[0, 0], [10, 0], [10, 20, 4]]);
    frameIs(posts.anchor("top-1"), [10, 0, 6], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    frameIs(posts.anchor("top-2"), [10, 20, 10], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    expect(() => posts.anchor("top")).toThrow('this shape has no anchor "top"; its anchors are "top-0", "top-1" and "top-2".');
    // A dash between name and number: "a" and "a1" over twelve copies are twenty-four names, none twice.
    const pair = box(1, 1, 1).anchor("a", frame()).anchor("a1", frame(0, 0, 1));
    const twelve = repeat(pair, Array.from({ length: 12 }, (_, i) => [3 * i, 0, 0] as [number, number, number]));
    expect(Object.keys(twelve.anchors()).length).toBe(24);
    frameIs(twelve.anchor("a1-10"), [30, 0, 1], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    // The same shape twice in a union is one anchor.
    frameIs(union(post, post).anchor("top"), [0, 0, 6], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  });

  test("a shape made from sections has none", () => {
    expect(() => extrude([[0, 0], [10, 0], [0, 10]], 5).anchor("usb")).toThrow('this shape has no anchors, so none is called "usb"');
  });

  test("offset and thicken move the surfaces a frame was declared on, so they drop it and say so", () => {
    expect(() => devBoard().offset(0.1).anchor("usb")).toThrow(
      "offset carries no anchors: it moves every surface by its distance, so a frame on a face would be left that far off it",
    );
  });

  test("an op that makes a new shape from this one drops them, and the read names it", () => {
    const [under] = devBoard().splitAt(0.5);
    expect(() => under.anchor("usb")).toThrow('"usb" is an anchor of a shape that splitAt made this one from, and splitAt carries no anchors');
    const [left] = union(box(5, 5, 5).at(-10, 0, 0), box(5, 5, 5).at(10, 0, 0)).anchor("a", frame()).pieces(2);
    expect(() => left.anchor("a")).toThrow("Read it before the pieces, or declare it again on what pieces returns");
  });
});

describe("names an object already has", () => {
  test("constructor, toString and valueOf are names like any other, through a union and anchors()", () => {
    const left = box(4, 4, 4).anchor("constructor", frame(0, 0, 2)).anchor("toString", frame(1, 0, 2));
    const both = union(left, box(4, 4, 4).at(10, 0, 0).anchor("valueOf", frame(10, 0, 2)));
    frameIs(both.anchor("constructor"), [0, 0, 2], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    expect(Object.keys(both.anchors()).sort()).toEqual(["constructor", "toString", "valueOf"]);
    const api = dsl as unknown as Record<string, unknown>;
    dsl.__parcadReadPartsWith(() => 'return { left: box(4, 4, 4).anchor("toString", frame()), right: box(4, 4, 4).at(9, 0, 0).anchor("valueOf", frame(9, 0, 0)) };', api);
    const imported = dsl.importPart("kit") as unknown as { anchors(): Record<string, Frame> };
    expect(Object.keys(imported.anchors()).sort()).toEqual(["toString", "valueOf"]);
  });
});

describe("refusals", () => {
  test("an unknown name lists the names there are, the nearest first", () => {
    const b = devBoard().anchor("led", frame(0, 10, 1)).anchor("hole1", frame(-8, 23, 1)).anchor("hole2", frame(8, 23, 1));
    expect(() => b.anchor("hole3")).toThrow('this shape has no anchor "hole3"; its anchors are "hole1", "hole2", "led" and "usb".');
    expect(() => b.anchor("USB2")).toThrow('its anchors are "usb", ');
  });

  test("a name is a word, declared once on a shape, for a frame", () => {
    const b = devBoard();
    expect(() => b.anchor("usb mouth", frame())).toThrow("anchor's name is a word of letters, digits, - and _, starting with a letter");
    expect(() => b.anchor("", frame())).toThrow("anchor's name is a word");
    expect(() => b.anchor("usb", frame())).toThrow('this shape already declares "usb"; a name is declared once on a shape');
    expect(() => b.anchor("tip", [0, 0, 1] as unknown as Frame)).toThrow("a point becomes a frame with frame(x, y, z)");
    expect(() => b.anchor("tip", box(1, 1, 1) as unknown as Frame)).toThrow("a shape's own frame is shape.frame()");
    expect(() => b.anchor("tip", frame().toLocal(frame(1, 0, 0)) as unknown as Frame)).toThrow("make it a frame again with deck.toWorld(local)");
    expect(() => (b.anchor as (...a: unknown[]) => unknown)("tip", frame(), frame())).toThrow("anchor takes a name and, to declare it, one frame");
  });

  test("a name carried from a part may be declared again on what it was made into", () => {
    const moved = devBoard().at(0, 0, 10);
    frameIs(moved.anchor("usb", frame(1, 2, 3)).anchor("usb"), [1, 2, 3], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  });

  test("in's box sides are not anchor names, and the refusal says mate", () => {
    expect(() => devBoard().in(frame(), "usb")).toThrow('write shape.mate(shape.anchor("usb"), frame)');
    // An anchor called by a side's word leaves the side meaning what it did.
    const flat = box(10, 10, 2).anchor("bottom", frame(0, 0, -1));
    near(flat.in(frame(0, 0, 5), "bottom").frame().origin, [0, 0, 6]);
  });

  test("a frame read from an anchor has no face to slide edge on", () => {
    expect(() => devBoard().anchor("usb").edge("+x")).toThrow("read from an anchor");
  });
});

describe("mate", () => {
  test("a lid's underside onto a box's top: origins meet, z axes opposed, x kept", () => {
    const base = box(40, 30, 20).in(frame(), "bottom");
    const lid = box(40, 30, 3).at(100, 0, 0);
    const seated = lid.mate(lid.face("-z"), base.face("+z"));
    near(seated.frame().origin, [0, 0, 21.5]);
    frameIs(seated.face("-z"), [0, 0, 20], [1, 0, 0], [0, -1, 0], [0, 0, -1]);
  });

  test("a plug's tip into a board's mouth wherever the board stands", () => {
    const board = devBoard().rotate("z", 30).at(5, 5, 8);
    const plug = box(8, 20, 2.4).at(0, 10, 1.2).anchor("tip", frame(0, 0, 1.2).facing("-y"));
    const plugged = plug.mate(plug.anchor("tip"), board.anchor("usb"));
    const mouth = board.anchor("usb");
    const tip = plugged.anchor("tip");
    near(tip.origin, mouth.origin);
    near(tip.z, mouth.z.map((v) => -v) as V);
    near(tip.x, mouth.x);
    near(tip.y, mouth.y.map((v) => -v) as V);
  });

  test("a turned frame turns what lands; a frame moved out leaves a gap", () => {
    const base = box(40, 30, 20).in(frame(), "bottom");
    const lid = box(40, 30, 3);
    const quarter = lid.mate(lid.face("-z").turn(90), base.face("+z").at(0, 0, 0.5));
    near(quarter.frame().origin, [0, 0, 22]);
    // mine's x (the lid's -Y, turned) lands on the target's x, so the lid's own +X goes to world +Y.
    near(quarter.frame().x, [0, 1, 0]);
  });

  test("a name both shapes declare mates them by it, an import's object too", () => {
    const board = devBoard().rotate("z", 30).at(5, 5, 8);
    const plug = box(8, 20, 2.4).at(0, 10, 1.2).anchor("usb", frame(0, 0, 1.2).facing("-y"));
    const byName = plug.mate(board, "usb");
    const byFrames = plug.mate(plug.anchor("usb"), board.anchor("usb"));
    frameIs(byName.anchor("usb"), byFrames.anchor("usb").origin, byFrames.anchor("usb").x, byFrames.anchor("usb").y, byFrames.anchor("usb").z);
    expect(() => box(1, 1, 1).mate(board, "usb")).toThrow('this shape has no anchors, so none is called "usb"');
    expect(() => plug.mate(box(1, 1, 1), "usb")).toThrow('this shape has no anchors, so none is called "usb"');
    const kit = Object.assign({ pcb: devBoard() }, {}) as Record<string, unknown>;
    Object.defineProperty(kit, "anchor", { value: (n: string) => (kit.pcb as dsl.Shape).anchor(n), enumerable: false });
    near(plug.mate(kit as unknown as dsl.Shape, "usb").anchor("usb").origin, MOUTH);
  });

  test("refuses a name, a local frame or one frame, naming the call", () => {
    const plug = box(8, 20, 2.4).anchor("tip", frame());
    const mouth = devBoard().anchor("usb");
    expect(() => plug.mate("tip" as unknown as Frame, mouth)).toThrow('"tip" is a name: mate(board, "tip") mates the anchors both shapes name that');
    expect(() => plug.mate(frame().toLocal(mouth) as unknown as Frame, mouth)).toThrow("deck.toWorld(local)");
    expect(() => (plug.mate as (...a: unknown[]) => unknown)(mouth)).toThrow("mate takes two frames");
  });
});

describe("anchors across importPart", () => {
  const api = dsl as unknown as Record<string, unknown>;
  const names = Object.keys(api);
  const run = (source: string, parts: Record<string, string>) => {
    dsl.__parcadReadPartsWith((name) => {
      if (!(name in parts)) throw new Error(`no part ${name}`);
      return parts[name];
    }, api);
    return new Function(...names, source)(...names.map((n) => api[n]));
  };
  const board = `const p = partParams({ length: 51 });
const pcb = box(21, p.length, 1).in(frame(), "bottom");
const usb = box(9, 7, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
return union(pcb, usb).anchor("usb", usb.face("-y"));`;

  test("an anchor survives importPart, its parameters and a move", () => {
    const mouth = run('return importPart("board", { length: 61 }).in(frame(0, 0, 20).turn(90)).anchor("usb");', { board }) as Frame;
    frameIs(mouth, [30.5, 0, 22.6], [0, 1, 0], [0, 0, 1], [1, 0, 0]);
  });

  test("a multi-body part's object reads an anchor off the one body that has it", () => {
    const kit = `const pcb = box(21, 51, 1).in(frame(), "bottom").anchor("hole", frame(8, 23, 1));
const cable = box(8, 20, 2.4).at(0, -40, 1.2).anchor("tip", frame(0, -30, 1.2).facing("+y"));
return { pcb, cable, checks: [] };`;
    const imported = run('return importPart("kit");', { kit }) as Record<string, unknown> & { anchor(n: string): Frame; anchors(): Record<string, Frame> };
    frameIs(imported.anchor("tip"), [0, -30, 1.2], [-1, 0, 0], [0, 0, 1], [0, 1, 0]);
    expect(Object.keys(imported)).toEqual(["pcb", "cable", "checks"]);
    expect(Object.keys(imported.anchors())).toEqual(["hole", "tip"]);
    expect(() => imported.anchor("tips")).toThrow('no body of kit has an anchor "tips"; its anchors are "tip" (cable) and "hole" (pcb).');
    const twice = `return { a: box(1, 1, 1).anchor("x", frame()), b: box(1, 1, 1).at(5, 0, 0).anchor("x", frame(5, 0, 0)) };`;
    expect(() => (run('return importPart("twice");', { twice }) as { anchor(n: string): Frame }).anchor("x")).toThrow(
      '"x" is an anchor of a and b, bodies of twice: read it from the one you mean, part.a.anchor("x").',
    );
    // A body named anchor stays a body.
    const named = `return { anchor: box(1, 1, 1), lid: box(1, 1, 1).at(0, 0, 2) };`;
    expect((run('return importPart("named");', { named }) as Record<string, unknown>).anchor).toBeInstanceOf(dsl.Shape);
  });
});

describe("anchors in the graph", () => {
  test("a part in one shape carries each anchor where it stands, for the kernel to measure, and says it needs a host that reads them", () => {
    const doc = dsl.build(devBoard().at(0, 0, 5));
    expect(doc.anchors).toEqual([{ name: "usb", origin: { x: 0, y: -25.5, z: 7.6 }, z: { x: 0, y: -1, z: 0 } }]);
    expect(doc.requires?.map((r) => r.feature)).toContain("anchors");
  });

  test("a part in bodies names the body each is on; a name two parts share goes once per copy", () => {
    const post = cylinder(2.5, 6).at(0, 0, 3);
    const posts = union(post.at(-10, 0).anchor("top", frame(-10, 0, 6)), post.at(10, 0).anchor("top", frame(10, 0, 6)));
    const doc = dsl.build({ board: devBoard(), posts });
    expect(doc.anchors?.map((a) => [a.name, a.body, a.origin.x])).toEqual([
      ["usb", "board", 0],
      ["top", "posts", -10],
      ["top", "posts", 10],
    ]);
  });

  test("a part with none carries no field and needs nothing new", () => {
    const doc = dsl.build(box(10, 10, 10));
    expect(doc.anchors).toBeUndefined();
    expect(doc.requires).toBeUndefined();
  });
});

describe("a frame as a motion's axis", () => {
  const hinge = frame(0, 30, 20).facing("+x");
  const base = box(40, 60, 20).at(0, 0, 10);
  const lid = box(40, 60, 3).at(0, 0, 21.5);

  test("a turns check and a joint take a hinge an anchor names: its z through its origin", () => {
    const doc = dsl.build({ base, lid, checks: [{ turns: { body: "lid", about: hinge, degrees: [0, 110] }, clearOf: ["base"], atLeast: 0.2 }] });
    const turns = (doc.checks?.[0] as { turns: { about: unknown; at: number[] } }).turns;
    // An axis that is one, within rounding, keeps its word, so the check reads "about x".
    expect(turns.about).toBe("x");
    const turned = frame().facing("+z").turn(90).tilt(90, "+y");
    expect(turned.z[1]).not.toBe(0);
    const round = dsl.build({ base, lid, checks: [{ turns: { body: "lid", about: turned, degrees: [0, 9] }, clearOf: ["base"] }] });
    expect((round.checks?.[0] as { turns: { about: unknown } }).turns.about).toBe("-x");
    near(turns.at as V, [0, 30, 20]);
    const tilted = dsl.build({ base, lid, checks: [{ turns: { body: "lid", about: hinge.tilt(30, "+y"), degrees: [0, 9] }, clearOf: ["base"] }] });
    expect(Array.isArray((tilted.checks?.[0] as { turns: { about: unknown } }).turns.about)).toBe(true);
    const mech = dsl.build({ base, lid, mechanism: { lid: { turns: { about: hinge, degrees: [0, 110] } } } });
    near(mech.mechanism?.joints[0].turns?.at as V, [0, 30, 20]);
  });

  test("a slide takes a rail's z, and a frame with an at besides is refused", () => {
    const doc = dsl.build({ base, lid, checks: [{ slides: { body: "lid", along: frame().facing("+y"), mm: [0, 40] }, clearOf: ["base"], atLeast: 0.2 }] });
    expect((doc.checks?.[0] as { slides: { along: unknown } }).slides.along).toBe("y");
    expect(() => dsl.build({ base, lid, checks: [{ turns: { body: "lid", about: hinge, at: [0, 0, 0], degrees: [0, 9] }, clearOf: ["base"] }] })).toThrow(
      "check 1: turns.about is a frame, which is its own axis and point",
    );
  });
});
