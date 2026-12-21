import { describe, expect, test } from "bun:test";
import { box, build, cone, cylinder, extrude, Frame, frame, revolve, sphere, text, torus, union } from "./dsl";

type V = [number, number, number];
const DEG = Math.PI / 180;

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

/** Where a shape's own point goes: placed in the frame, read back through its own frame(). */
const pointOf = (f: Frame, p: V) => f.at(p[0], p[1], p[2]).origin;

describe("a box's faces", () => {
  const b = box(80, 70, 6).at(0, 0, 3);

  test("each face's frame looks at it from outside: z out, y up (or +Y on top, -Y under), x right", () => {
    frameIs(b.face("+z"), [0, 0, 6], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    frameIs(b.face("-z"), [0, 0, 0], [1, 0, 0], [0, -1, 0], [0, 0, -1]);
    frameIs(b.face("-y"), [0, -35, 3], [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    frameIs(b.face("+y"), [0, 35, 3], [-1, 0, 0], [0, 0, 1], [0, 1, 0]);
    frameIs(b.face("+x"), [40, 0, 3], [0, 1, 0], [0, 0, 1], [1, 0, 0]);
    frameIs(b.face("-x"), [-40, 0, 3], [0, -1, 0], [0, 0, 1], [-1, 0, 0]);
  });

  test("words name the same faces as axes", () => {
    for (const [word, axis] of [["top", "+z"], ["bottom", "-z"], ["front", "-y"], ["back", "+y"], ["left", "-x"], ["right", "+x"]] as const) {
      near(b.face(word).origin, b.face(axis).origin);
    }
  });

  test("edge slides to the face's edge in line with the origin", () => {
    near(b.face("+z").edge("+y").origin, [0, 35, 6]);
    near(b.face("+z").at(10, 0).edge("-x").origin, [-40, 0, 6]);
    near(b.face("+z").at(10, 0).edge("+y").origin, [10, 35, 6]);
    near(b.face("-y").edge("+y").origin, [0, -35, 6]);
  });

  test("a face of a turned box is the one that points that way now", () => {
    const turned = box(10, 20, 30).rotate("x", 90);
    // +Z went to -Y: the old top is the front now
    near(turned.face("-y").origin, [0, -15, 0]);
    expect(() => box(10, 10, 10).rotate("z", 45).face("+x")).toThrow(/two faces .* point "\+x" equally/);
    near(box(10, 10, 10).rotate("z", 45).face([1, 1, 0]).origin, [5 * Math.SQRT1_2, 5 * Math.SQRT1_2, 0]);
  });
});

describe("the phone stand, in closed form", () => {
  const s = Math.sin(65 * DEG);
  const c = Math.cos(65 * DEG);
  const base = box(80, 70, 6).at(0, 0, 3);
  const hinge = base.face("+z").edge("+y").at(0, -20).tilt(25, "+y");
  const back = box(80, 4, 100).at(0, 2, 50).in(hinge);
  const phone = box(75, 11, 150).at(0, -5.5, 75).in(hinge);

  test("tilt leans z toward the side named, hinged on the origin", () => {
    frameIs(hinge, [0, 15, 6], [1, 0, 0], [0, s, -c], [0, c, s]);
  });

  test("the back's front face is on the hinge line and leans back 25°", () => {
    const front = back.face("-y");
    near(front.z, [0, -s, c]);
    near(front.y, [0, c, s]);
    near(front.edge("-y").origin, [0, 15, 6]);
    // the top end leans forward of upright, so up it is toward the front edge
    near(back.face("+z").edge("+y").origin, [0, 15 + 100 * c, 6 + 100 * s]);
  });

  test("the phone's lower front edge is 11 mm out from the back", () => {
    const toe = phone.face("-y").edge("-y");
    near(toe.origin, [0, 15 - 11 * s, 6 + 11 * c]);
    near(pointOf(phone.face("+z"), [0, 0, 0]), [0, 15 + 150 * c - 5.5 * s, 6 + 150 * s + 5.5 * c]);
  });
});

describe("an extrude's faces", () => {
  const t = Math.tan(20 * DEG);
  const wedge = extrude([[-30, 0], [30, 0], [30, 10 + 60 * t], [-30, 10]], 50).rotate("x", 90).rotate("z", 90);

  test("a straight edge's wall: the middle of the edge halfway up, square to it", () => {
    const slope = wedge.face("+z");
    near(slope.origin, [0, 0, 10 + 30 * t]);
    near(slope.z, [0, -Math.sin(20 * DEG), Math.cos(20 * DEG)]);
    near(slope.x, [1, 0, 0]);
    near(slope.edge("+y").origin, [0, 30, 10 + 60 * t]);
    near(wedge.face("-y").origin, [0, -30, 5]);
  });

  test("the ends take the outline's own 0, 0", () => {
    const plate = extrude([[0, 0], [40, 0], [40, 20], [0, 20]], 4);
    near(plate.face("+z").origin, [0, 0, 2]);
    near(plate.face("+z").edge("+x").origin, [40, 0, 2]);
  });

  test("rounds trim the walls and bound the ends", () => {
    const r = 4;
    const plate = extrude([{ at: [-30, -15], round: r }, { at: [30, -15], round: r }, { at: [30, 15], round: r }, { at: [-30, 15], round: r }], 3);
    near(plate.face("+y").origin, [0, 15, 0]);
    near(plate.face("+z").edge("+x").origin, [30, 0, 1.5]);
    // a square on its corner: the round's arc is the furthest point, r·√2 − r short of the sharp corner
    const diamond = extrude([{ at: [20, 0], round: r }, { at: [0, 20], round: r }, { at: [-20, 0], round: r }, { at: [0, -20], round: r }], 3);
    near(diamond.face("+z").edge("+x").origin, [20 - r * Math.SQRT2 + r, 0, 1.5]);
    const wall = diamond.face([1, 1, 0]);
    near(wall.origin, [10, 10, 0]);
  });

  test("a clockwise outline still faces its walls out", () => {
    const cw = extrude([[0, 0], [0, 20], [40, 20], [40, 0]], 4);
    near(cw.face("+x").origin, [40, 10, 0]);
    near(cw.face("+x").z, [1, 0, 0]);
  });

  test("a drafted extrude has its ends and no walls; a curved one no outline to slide on", () => {
    const drafted = extrude([[-5, -5], [5, -5], [5, 5], [-5, 5]], 10, { draft: 5 });
    near(drafted.face("+z").origin, [0, 0, 5]);
    expect(() => drafted.face("+x")).toThrow(/no flat face/);
    expect(() => drafted.face("+z").edge("+x")).toThrow(/edge slides/);
    const slot = extrude([[-8, -4], [8, -4], { through: [12, 0] }, [8, 4], [-8, 4], { through: [-12, 0] }], 5);
    near(slot.face("-y").origin, [0, -4, 0]);
    expect(() => slot.face("+z").edge("+x")).toThrow(/edge slides/);
  });
});

describe("round primitives", () => {
  test("a cylinder's ends and its frame follow its moves", () => {
    const rod = cylinder(4, 30).rotate("x", 30).at(0, 0, 20);
    const axis: V = [0, -Math.sin(30 * DEG), Math.cos(30 * DEG)];
    near(rod.frame().z, axis);
    near(rod.face(axis).origin, [0, 15 * axis[1], 20 + 15 * axis[2]]);
    near(rod.face(axis).edge("+x").origin, [4, 15 * axis[1], 20 + 15 * axis[2]]);
  });

  test("a scaled end is an ellipse", () => {
    const disc = cylinder(10, 2).scale(2, 1, 1);
    near(disc.face("+z").edge("+x").origin, [20, 0, 1]);
    near(disc.face("+z").edge("+y").origin, [0, 10, 1]);
    const turned = cylinder(10, 2).scale(2, 1, 1).rotate("z", 30);
    const a = 30 * DEG;
    // the ellipse's reach along X: √((20·cos a)² + (10·sin a)²)
    near(turned.face("+z").edge("+x").origin, [Math.hypot(20 * Math.cos(a), 10 * Math.sin(a)), 0, 1]);
  });

  test("a cone has an end where its radius is not zero", () => {
    const tip = cone(5, 0, 10);
    near(tip.face("-z").origin, [0, 0, -5]);
    expect(() => tip.face("+z")).toThrow(/no flat face of this cone points within 60°/);
  });

  test("a sphere has none, a part torus its two ends", () => {
    expect(() => sphere(5).face("+z")).toThrow(/a sphere has no flat face/);
    near(sphere(5).at(1, 2, 3).frame().origin, [1, 2, 3]);
    const quarter = torus(20, 3, { sweep: 90 });
    near(quarter.face("-y").origin, [20, 0, 0]);
    near(quarter.face("-x").origin, [0, 20, 0]);
  });
});

describe("mirrors", () => {
  test("a mirrored face points out and its frame stays right-handed", () => {
    const m = box(10, 20, 30).at(20, 0, 0).mirror("x");
    const f = m.face("-x");
    near(f.origin, [-25, 0, 0]);
    near(f.z, [-1, 0, 0]);
    near(f.x, [0, -1, 0]);
    const fr = m.frame();
    near(fr.z, [0, 0, 1]);
    near(fr.x, [-1, 0, 0]);
    near(fr.y, [0, -1, 0]);
  });
});

describe("frames of the script's own", () => {
  test("turn, flip and at keep a right-handed frame", () => {
    const deck = frame(0, 0, 20).tilt(12, "-y");
    const s = Math.sin(12 * DEG);
    const c = Math.cos(12 * DEG);
    frameIs(deck, [0, 0, 20], [1, 0, 0], [0, c, s], [0, -s, c]);
    const turned = deck.turn(90);
    frameIs(turned, [0, 0, 20], [0, c, s], [-1, 0, 0], [0, -s, c]);
    frameIs(deck.flip(), [0, 0, 20], [1, 0, 0], [0, -c, -s], [0, s, -c]);
    near(deck.at(0, 10, 2).origin, [0, 10 * c - 2 * s, 20 + 10 * s + 2 * c]);
    frameIs(frame().tilt(30, "+x"), [0, 0, 0], [Math.cos(30 * DEG), 0, -Math.sin(30 * DEG)], [0, 1, 0], [Math.sin(30 * DEG), 0, Math.cos(30 * DEG)]);
  });

  test("a shape placed in a frame has its own frame there", () => {
    const deck = frame(5, 6, 7).tilt(12, "-y").turn(30);
    const key = box(22, 28, 3).in(deck);
    frameIs(key.frame(), deck.origin, deck.x, deck.y, deck.z);
    near(key.face(deck.z).origin, deck.at(0, 0, 1.5).origin);
  });
});

describe("what it refuses, and how", () => {
  test("a union's face resolves symbolically in the kernel, and a fillet or cut keeps the face as made", () => {
    const u = union(box(10, 10, 10), cylinder(3, 20));
    const top = u.face("+z");
    expect(() => top.origin).toThrow(/resolved in the kernel/);
    const placed = build(box(4, 4, 4).in(top, "bottom"));
    expect(placed.nodes[placed.root]).toMatchObject({
      op: "place",
      target: { kind: "of_face", selector: { facing: "+z", at: { z: "max" } } },
      anchor: { kind: "box_sides", x: "origin", y: "origin", z: "min" },
    });
    const frontPlaced = build(box(4, 4, 4).in(u.face("front"), "bottom"));
    expect(frontPlaced.nodes[frontPlaced.root]).toMatchObject({
      op: "place",
      target: { kind: "of_face", selector: { facing: "-y", at: { y: "min" } } },
    });
    const block = box(40, 20, 10).at(0, 0, 5);
    frameIs(block.edges("|Z").fillet(1).face("+z"), [0, 0, 10], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
    near(block.cut(cylinder(3, 20)).face("+z").edge("+x").origin, [20, 0, 10]);
    near(block.edges(">Z").chamfer(1).expect({ count: 4 }).face("-y").origin, [0, -10, 5]);
    const filletedPlaced = build(block.edges("|Z").fillet(1).in(frame(), "bottom"));
    expect(filletedPlaced.nodes[filletedPlaced.root]).toMatchObject({
      op: "place",
      anchor: { kind: "box_sides", x: "origin", y: "origin", z: "min" },
    });
  });

  test("a misspelt direction names the spellings", () => {
    expect(() => box(1, 1, 1).face("up" as never)).toThrow(/face takes the way the face points: "\+z" \(or "top"\)/);
    expect(() => box(1, 1, 1).in({ origin: [0, 0, 0] } as never)).toThrow(/in takes a frame/);
    expect(() => frame().tilt(10, "+z" as never)).toThrow(/tilt takes an angle in degrees and the side/);
    expect(() => frame().edge("+x")).toThrow(/edge slides/);
  });

  test("text takes a face frame in on", () => {
    const plate = box(60, 20, 3).at(0, 0, 1.5);
    expect(() => text("PUMP 2", 6, 1, { on: plate.face("+z") })).not.toThrow();
  });
});

describe("an anchor: which point of the shape lands on the frame", () => {
  test("a box stands on the bed, and on another's top, by its bottom", () => {
    const base = box(80, 70, 6).in(frame(), "bottom");
    near(base.face("-z").origin, [0, 0, 0]);
    const post = cylinder(5, 20).in(base.face("+z"), "bottom");
    near(post.face("+z").origin, [0, 0, 26]);
    const corner = box(10, 10, 10).in(base.face("+z").edge("-x").edge("-y"), "bottom left front");
    near(corner.face("-x").origin, [-40, -30, 11]);
  });

  test("the phone stand's back by its lower front edge equals the hand offset", () => {
    const hinge = box(80, 70, 6).at(0, 0, 3).face("+z").edge("+y").at(0, -20).tilt(25, "+y");
    const byHand = box(80, 4, 100).at(0, 2, 50).in(hinge);
    const byAnchor = box(80, 4, 100).in(hinge, "bottom front");
    for (const side of ["-y", "+z", "-z"] as const) near(byAnchor.face(side).origin, byHand.face(side).origin);
  });

  test("a turned cylinder, a sphere and a torus give their exact extents", () => {
    // lying along X, its bottom is its side, r below the axis
    near(cylinder(5, 20).rotate("y", 90).in(frame(), "bottom").frame().origin, [0, 0, 5]);
    // a ball hung by its top: only z moves, its x and y stay where they were
    near(sphere(5).at(1, 2, 3).in(frame(0, 0, 10), "top").frame().origin, [1, 2, 5]);
    near(sphere(5).scale(1, 1, 2).in(frame(), "bottom").frame().origin, [0, 0, 10]);
    // a ring flat on the bed, and stood on its edge
    near(torus(20, 3).in(frame(), "bottom").frame().origin, [0, 0, 3]);
    near(torus(20, 3).rotate("x", 90).in(frame(), "bottom").frame().origin, [0, 0, 23]);
    // a quarter ring from +X to +Y spans x and y from -3 to 23: its left side at x = -3; y keeps its origin, or centres on the box
    near(torus(20, 3, { sweep: 90 }).in(frame(), "left").frame().origin, [3, 0, 0]);
    near(torus(20, 3, { sweep: 90 }).in(frame(), "left center").frame().origin, [3, -10, 0]);
  });

  test("a rounded outline and a revolve read to their curves", () => {
    const r = 4;
    const diamond = extrude([{ at: [20, 0], round: r }, { at: [0, 20], round: r }, { at: [-20, 0], round: r }, { at: [0, -20], round: r }], 3);
    near(diamond.in(frame(), "right").frame().origin, [-(20 - r * Math.SQRT2 + r), 0, 0]);
    const cup = revolve([[0, 0], [15, 0], [12, 30], [0, 30]]);
    near(cup.in(frame(), "bottom left").frame().origin, [15, 0, 0]);
  });

  test("a union's size is its parts', where they stand", () => {
    const peg = union(box(10, 10, 10), cylinder(2, 20).at(0, 0, 15));
    near(peg.in(frame(), "bottom").frame().origin, [0, 0, 5]);
    near(peg.in(frame(), "top").frame().origin, [0, 0, -25]);
  });

  test("a cut or blend resolves its anchor in the kernel, and a misspelt side is still refused", () => {
    const holed = box(10, 10, 10).cut(cylinder(2, 20));
    const holedDoc = build(holed.in(frame(), "bottom"));
    expect(holedDoc.nodes[holedDoc.root]).toMatchObject({
      op: "place",
      anchor: { kind: "box_sides", x: "origin", y: "origin", z: "min" },
    });
    const blendedDoc = build(union(box(10, 10, 10), box(5, 5, 20), { blend: 1 }).in(frame(), "bottom"));
    expect(blendedDoc.nodes[blendedDoc.root]).toMatchObject({
      op: "place",
      anchor: { kind: "box_sides", x: "origin", y: "origin", z: "min" },
    });
    expect(() => box(1, 1, 1).in(frame(), "upside")).toThrow(/"upside" is not a side/);
    expect(() => box(1, 1, 1).in(frame(), "top bottom")).toThrow(/names two sides along one axis/);
  });
});

describe("a turn about an axis through a point", () => {
  test("a lid swung about its hinge equals the hand pivot", () => {
    const lid = box(60, 40, 4).at(0, 20, 22);
    const swung = lid.rotate("x", 100, { at: [0, 0, 20] });
    const byHand = lid.at(0, 0, -20).rotate("x", 100).at(0, 0, 20);
    for (const side of ["+z", "-z", "+y"] as const) near(swung.face(side).origin, byHand.face(side).origin);
    expect(() => lid.rotate("x", 90, { at: [0, 0] } as never)).toThrow(/about an axis through a point/);
  });

  test("a frame's axis turns a shape too", () => {
    const tilted = frame().tilt(30, "+y");
    near(box(1, 1, 1).rotate(tilted.x, 90).frame().x, tilted.x);
  });
});

describe("an outline drawn off centre keeps its place", () => {
  test("an anchor moves only the axes it names", () => {
    const tab = extrude([[0, 0], [30, 0], [30, 10], [0, 10]], 4);
    near(tab.in(frame(), "bottom").frame().origin, [0, 0, 2]);
    near(tab.in(frame(), "bottom center").frame().origin, [-15, -5, 2]);
    near(tab.in(frame(), "center").frame().origin, [-15, -5, 0]);
  });
});

describe("frames from a drawing's coordinates and a direction", () => {
  test("over drops a world point onto the frame's plane", () => {
    const back = box(60, 20, 30).at(0, 10, 15).face("+y");
    frameIs(back.over([12, 50, 7]), [12, 20, 7], [-1, 0, 0], [0, 0, 1], [0, 1, 0]);
    near(back.over([12, 50, 7]).edge("+y").origin, [12, 20, 30]);
    expect(() => back.over([1, 2] as never)).toThrow(/over takes a world point/);
  });

  test("facing turns a frame to look like a face pointing that way", () => {
    frameIs(frame(0, 20, 30).facing("+x"), [0, 20, 30], [0, 1, 0], [0, 0, 1], [1, 0, 0]);
    frameIs(frame().facing("front"), [0, 0, 0], [1, 0, 0], [0, 0, 1], [0, -1, 0]);
    near(cylinder(2, 40).in(frame(0, 20, 30).facing("+x")).face("+x").origin, [20, 20, 30]);
    expect(() => frame().facing("up" as never)).toThrow(/facing takes a direction/);
    // a profile drawn on the YZ plane, as two quarter turns would put it
    const profile: [number, number][] = [[-30, 0], [30, 0], [30, 20], [-30, 10]];
    const byTurns = extrude(profile, 50).rotate("x", 90).rotate("z", 90);
    const byFacing = extrude(profile, 50).in(frame().facing("+x"));
    for (const side of ["+z", "-y", "+x"] as const) near(byFacing.face(side).origin, byTurns.face(side).origin);
  });
});

describe("the way back: toLocal, toWorld and reach", () => {
  const s = Math.sin(12 * DEG);
  const c = Math.cos(12 * DEG);
  const deck = frame(0, 0, 20).tilt(12, "-y");
  const frames: [string, Frame][] = [
    ["a tilted deck", deck],
    ["turned and moved", frame(5, -6, 7).tilt(12, "-y").turn(30).at(3, 4, 5)],
    ["leaning toward +x", frame(1, 2, 3).tilt(40, "+x").turn(-75)],
    ["a turned box's face", box(10, 20, 30).rotate("x", 37).rotate("z", 21).at(4, 5, 6).face("+y")],
    ["a mirrored shape's frame", cylinder(3, 10).rotate("y", 25).mirror("x").at(-3, 2, 1).frame()],
    ["flipped", deck.flip()],
  ];
  const points: V[] = [[0, 0, 0], [10, -5, 33], [-120.5, 47.25, -3], [1e-3, 2e3, -7]];

  for (const [what, f] of frames) {
    test(`${what}: toWorld undoes toLocal, both ways, and toLocal undoes at`, () => {
      for (const p of points) {
        near(f.toWorld(f.toLocal(p)), p);
        near(f.toLocal(f.toWorld(p)), p);
        near(f.toLocal(f.at(p[0], p[1], p[2]).origin), p);
        near(f.toWorld(p), f.at(p[0], p[1], p[2]).origin);
      }
    });
  }

  test("a world point on the deck, in closed form", () => {
    // the hand formula a 66-body assembly carried beside its deck frame
    for (const [x, y, z] of points) near(deck.toLocal([x, y, z]), [x, y * c + (z - 20) * s, -y * s + (z - 20) * c]);
  });

  test("the point is never changed, and a new one comes back", () => {
    const p: V = [10, -5, 33];
    const local = deck.toLocal(p);
    const world = deck.toWorld(p);
    expect(p).toEqual([10, -5, 33]);
    expect(local).not.toBe(p);
    expect(world).not.toBe(p);
  });

  test("a frame comes back as local numbers, and toWorld makes it a frame again", () => {
    const seat = deck.at(5, 10, 3).turn(30);
    const key = box(22, 28, 3).in(seat);
    const local = deck.toLocal(key.frame());
    expect(local).not.toBeInstanceOf(Frame);
    expect(local.local).toBe(true);
    near(local.origin, [5, 10, 3]);
    near(local.x, [Math.cos(30 * DEG), Math.sin(30 * DEG), 0]);
    near(local.y, [-Math.sin(30 * DEG), Math.cos(30 * DEG), 0]);
    near(local.z, [0, 0, 1]);
    const again = deck.toWorld(local);
    expect(again).toBeInstanceOf(Frame);
    frameIs(again, seat.origin, seat.x, seat.y, seat.z);
  });

  test("reach slides along the frame's own axis to one world coordinate", () => {
    // up the deck's slope to world height 40
    const up = deck.reach("y", { z: 40 });
    near(up.origin, [0, (20 / s) * c, 40]);
    frameIs(up, up.origin, deck.x, deck.y, deck.z);
    expect(deck.toLocal(up.origin)[1]).toBeCloseTo(20 / s, 9);
    // square to the deck from 25 up its slope, down to world height 3: the hand formulas it replaces
    const v = 25;
    const z = 3;
    const w = (z - 20 - v * s) / c;
    const down = deck.at(0, v).reach("z", { z });
    near(down.origin, [0, v * c - w * s, z]);
    expect(deck.toLocal(down.origin)[2]).toBeCloseTo(w, 9);
    // a negative slide, and a world x or y as the target
    near(frame(0, 0, 0).turn(90).reach("x", { y: -7 }).origin, [0, -7, 0]);
    near(deck.reach("z", { y: 10 }).origin, [0, 10, 20 - 10 * (c / s)]);
  });

  test("reach keeps the face a frame came from, so edge still slides on it", () => {
    const plate = box(80, 60, 3).in(deck, "bottom");
    const line = plate.face("+z").reach("y", { z: 25 });
    expect(line.origin[2]).toBeCloseTo(25, 9);
    near(line.edge("+x").origin, [40, line.origin[1], 25]);
  });

  test("what it refuses, each time naming the fix", () => {
    expect(() => deck.toLocal([1, Number.NaN, 2] as V)).toThrow(/toLocal takes one world point \[x, y, z\] or one frame/);
    expect(() => deck.toLocal([1, 2] as never)).toThrow(/toLocal takes one world point/);
    expect(() => (deck.toLocal as unknown as (...a: number[]) => unknown).call(deck, 10, -5, 33)).toThrow(/one array in brackets.*Got \.toLocal\(10, -5, 33\)/);
    expect(() => (deck.toWorld as unknown as (...a: number[]) => unknown).call(deck, 0, 25, 3)).toThrow(/one array in brackets/);
    expect(() => deck.toLocal(box(1, 2, 3) as never)).toThrow(/shape\.frame\(\): deck\.toLocal\(key\.frame\(\)\)/);
    expect(() => deck.toWorld([1, 2, Infinity] as V)).toThrow(/toWorld takes a point in this frame's own coordinates/);
    expect(() => deck.toWorld(deck as never)).toThrow(/a frame is in world mm already, so place in it with shape\.in\(frame\)/);
    const skewed = { origin: [0, 0, 0], x: [1, 0, 0], y: [1, 1, 0], z: [0, 0, 1] };
    expect(() => deck.toWorld(skewed as never)).toThrow(/square to each other/);
    const local = deck.toLocal(frame(1, 2, 3));
    expect(() => box(1, 1, 1).in(local as never)).toThrow(/what toLocal returns.*shape\.in\(deck\.toWorld\(local\)\)/);
    expect(() => deck.reach("w" as never, { z: 4 })).toThrow(/reach takes one of the frame's own axes, "x", "y" or "z"/);
    expect(() => deck.reach("+y" as never, { z: 4 })).toThrow(/the axis has no sign: \.reach\("y", \{ z: 40 \}\)/);
    expect(() => deck.reach("y", {} as never)).toThrow(/reach needs the one world coordinate to slide to/);
    expect(() => deck.reach("y", undefined as never)).toThrow(/reach needs the one world coordinate/);
    expect(() => deck.reach("y", { y: 1, z: 4 } as never)).toThrow(/one world coordinate at a time, not y and z/);
    expect(() => deck.reach("y", { height: 40 } as never)).toThrow(/named x, y or z, not "height"/);
    expect(() => deck.reach("y", { z: Number.NaN })).toThrow(/reach slides to a world z in mm/);
    expect(() => deck.reach("x", { z: 40 })).toThrow(/the frame's x never changes world z.*Its z does: \.reach\("z", \{ z: 40 \}\)/);
    expect(() => frame().reach("x", { y: 3 })).toThrow(/Its y does: \.reach\("y", \{ y: 3 \}\)/);
    // all but square: a hundred-thousandth of a degree would slide it 29 km
    expect(() => frame().tilt(0.00001, "+y").reach("y", { z: 5 })).toThrow(
      /slide the frame 28600000 mm along its y, past the 10 m reach stops at: its y runs within 0\.00001° of square to world z\. Its z does: \.reach\("z", \{ z: 5 \}\)/,
    );
    expect(() => frame().reach("z", { z: 20_000 })).toThrow(/the target is that far from the frame's origin/);
    near(frame().tilt(1, "+y").reach("y", { z: 5 }).origin, [0, -5 / Math.tan(1 * DEG), 5]);
    // one point or frame a call, and reach's two arguments, nothing dropped
    expect(() => (deck.toLocal as unknown as (...a: unknown[]) => unknown).call(deck, [1, 2, 3], [4, 5, 6])).toThrow(
      /takes one world point.*points\.map\(\(p\) => deck\.toLocal\(p\)\).*Got \.toLocal\(\[1,2,3\], \[4,5,6\]\)/,
    );
    expect(() => (deck.toWorld as unknown as (...a: unknown[]) => unknown).call(deck, [1, 2, 3], [4, 5, 6])).toThrow(/points\.map/);
    expect(() => (deck.reach as unknown as (...a: unknown[]) => unknown).call(deck, "y", { z: 4 }, { z: 5 })).toThrow(/nothing more/);
  });
});
