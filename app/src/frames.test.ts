import { describe, expect, test } from "bun:test";
import { box, cone, cylinder, extrude, Frame, frame, sphere, text, torus, union } from "./dsl";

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
  test("a frame is not read off a built part yet", () => {
    expect(() => union(box(10, 10, 10), cylinder(3, 20)).face("+z")).toThrow(/This shape is a union: take the face from a shape it was made of/);
    expect(() => box(10, 10, 10).edges("|Z").fillet(1).face("+z")).toThrow(/This shape is a fillet/);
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
