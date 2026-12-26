import { describe, expect, test } from "bun:test";

import { bodyPoses, mechanismsOf, motionsOf, poseAt, slidersOf, travelPoses, valueAt, type Mechanism } from "./motion";
import type { MotionReport } from "./state";

/** The lid's three checks as eval/scripts/hinged-box.js's build reports them. */
const hinge = { axis: [1, 0, 0] as [number, number, number], at: [0, -28, 16.2] as [number, number, number] };
const lid: MotionReport[] = [
  {
    check: "turns lid about x at (0, -28, 16.2) 0° to -170° clearOf base atLeast 0.3",
    verdict: "passed",
    body: "lid",
    turn: { ...hinge, degrees: [0, -170] },
    at_degrees: -170,
    // The kernel's own transform at that pose, from the reply.
    worst_pose: [
      1, 0, 0, 0, 0, -0.984807753012208, 0.17364817766693028, -58.387717562546094, 0, -0.17364817766693028,
      -0.984807753012208, 27.291736624123722, 0, 0, 0, 1,
    ],
    measurements: 414566,
  },
  {
    check: "turns lid about x at (0, -28, 16.2) -170° to -180° catches base deeperThan 0.2",
    verdict: "passed",
    body: "lid",
    turn: { ...hinge, degrees: [-170, -180] },
    at_degrees: -179.258,
    measurements: 34,
  },
  {
    check: "turns lid about x at (0, -28, 16.2) 0° to -170° clearOf object atLeast 0.3",
    verdict: "failed",
    body: "lid",
    turn: { ...hinge, degrees: [0, -170] },
    at_degrees: -165.85,
    measurements: 26,
  },
];

describe("motionsOf", () => {
  test("checks on one pin are one motion over every range they name, from the drawn pose", () => {
    const [motion, ...rest] = motionsOf(lid);
    expect(rest).toEqual([]);
    expect(motion.label).toBe("lid");
    expect(motion.moves).toMatchObject([{ body: "lid", kind: "turn", knots: [[0, 0], [1, -180]] }]);
    expect(motion.failsAt[0]).toBeCloseTo(165.85 / 180, 12);
  });

  test("another point on the same pin is the same motion", () => {
    const along = { ...lid[1], turn: { ...hinge, at: [40, -28, 16.2] as [number, number, number], degrees: [-170, -180] as [number, number] } };
    expect(motionsOf([lid[0], along])).toHaveLength(1);
  });

  test("a body that slides two ways has two motions, and a range that leaves the drawn pose still starts there", () => {
    const slide = (direction: [number, number, number], mm: [number, number]): MotionReport => ({
      check: "",
      verdict: "passed",
      body: "drawer",
      slide: { direction, mm },
      measurements: 1,
    });
    const motions = motionsOf([slide([0, 1, 0], [0, 60]), slide([0, 0, 1], [2, 5]), slide([0, 1, 0], [-10, 0])]);
    expect(motions.map((m) => [m.label, m.moves[0].axis, m.moves[0].knots])).toEqual([
      ["drawer y", [0, 1, 0], [[0, -10], [1, 60]]],
      ["drawer z", [0, 0, 1], [[0, 0], [1, 5]]],
    ]);
  });
});

describe("poseAt", () => {
  test("is the kernel's own transform at the pose it measured", () => {
    const [move] = motionsOf(lid)[0].moves;
    const pose = poseAt(move, valueAt(move, 170 / 180));
    lid[0].worst_pose!.forEach((value, i) => expect(pose[i]).toBeCloseTo(value, 12));
  });

  test("leaves the pin where it is", () => {
    const [move] = motionsOf(lid)[0].moves;
    const pose = poseAt(move, -97);
    const [x, y, z] = hinge.at;
    const moved = [0, 1, 2].map((row) => pose[row * 4] * x + pose[row * 4 + 1] * y + pose[row * 4 + 2] * z + pose[row * 4 + 3]);
    moved.forEach((value, i) => expect(value).toBeCloseTo(hinge.at[i], 12));
  });

  test("slides along the direction by the value", () => {
    const [move] = motionsOf([{ check: "", verdict: "passed", body: "drawer", slide: { direction: [0, 1, 0], mm: [0, 60] }, measurements: 1 }])[0].moves;
    expect(poseAt(move, 35)).toEqual([1, 0, 0, 0, 0, 1, 0, 35, 0, 0, 1, 0, 0, 0, 0, 1]);
  });
});

describe("bodyPoses", () => {
  test("a body's motions add up, and a body that does not move has no pose", () => {
    const slide = (direction: [number, number, number]): MotionReport => ({
      check: "",
      verdict: "passed",
      body: "drawer",
      slide: { direction, mm: [0, 60] },
      measurements: 1,
    });
    const poses = bodyPoses(motionsOf([slide([0, 1, 0]), slide([0, 0, 1])]), [0.5, 4 / 60]);
    expect(poses.get("drawer")).toEqual([1, 0, 0, 0, 0, 1, 0, 30, 0, 0, 1, 4, 0, 0, 0, 1]);
    expect(poses.has("frame")).toBe(false);
  });
});

describe("a mechanism", () => {
  const axisZ: [number, number, number] = [0, 0, 1];
  const [mesh] = mechanismsOf({
    mechanism: {
      drive: [0, 28],
      joints: [
        { body: "pinion", kind: "turn", axis: axisZ, at: [0, 0, 0], knots: [[0, 0], [28, 360]] },
        { body: "wheel", kind: "turn", axis: axisZ, at: [50, 0, 0], knots: [[0, 0], [28, -240]] },
        { body: "cap", kind: "rides", parent: "wheel" },
      ],
    },
    checks: {
      verdict: "failed",
      passed: 0,
      mechanism: [{ check: "", verdict: "failed", kind: "moves", at_drive: 7, measurements: 3 }],
    },
  });

  test("is one slider over its own drive, named for the first body that moves, marked where a check fails", () => {
    expect(mesh.label).toBe("pinion");
    expect(mesh.drive).toEqual([0, 28]);
    expect(mesh.failsAt).toEqual([7]);
    expect(mesh.moves.map((move) => valueAt(move, 7))).toEqual([90, -60, 0]);
  });

  test("moves every body it names on one drive, a rider with the body that carries it", () => {
    const poses = bodyPoses([mesh], [7]);
    expect(poses.get("pinion")![1]).toBeCloseTo(-1, 12);
    expect(poses.get("wheel")![1]).toBeCloseTo(Math.sin(Math.PI / 3), 12);
    poses.get("cap")!.forEach((v, i) => expect(v).toBeCloseTo(poses.get("wheel")![i], 12));
  });

  test("reads its knots straight between, and holds at the ends", () => {
    const lift = { ...mesh.moves[1], knots: [[0, 0], [10, 2], [20, 10]] as [number, number][] };
    expect([5, 10, 15, -3, 25].map((d) => valueAt(lift, d))).toEqual([1, 2, 6, 0, 10]);
  });

  test("a body carried by a turning one turns with it about the parent's pin, then its own", () => {
    const arm = {
      label: "arm",
      drive: [0, 1] as [number, number],
      moves: [
        { body: "arm", kind: "turn" as const, axis: axisZ, at: [0, 0, 0] as [number, number, number], knots: [[0, 0], [1, 90]] as [number, number][] },
        { body: "hand", kind: "slide" as const, axis: [1, 0, 0] as [number, number, number], at: [0, 0, 0] as [number, number, number], parent: "arm", knots: [[0, 0], [1, 10]] as [number, number][] },
      ],
      failsAt: [],
    };
    // At the end the hand has slid 10 along x and the arm has turned it a quarter: it sits at +y.
    const hand = bodyPoses([arm], [1]).get("hand")!;
    expect(hand[3]).toBeCloseTo(0, 12);
    expect(hand[7]).toBeCloseTo(10, 12);
  });
});

describe("travelPoses", () => {
  const turn = (knots: [number, number][]): Mechanism => ({
    label: "lever",
    drive: [0, 1],
    moves: [{ body: "lever", kind: "turn", axis: [0, 1, 0], at: [0, 0, 0], knots }],
    failsAt: [],
  });
  const zOf = (pose: number[], [x, y, z]: [number, number, number]) => pose[8] * x + pose[9] * y + pose[10] * z + pose[11];

  test("finds the bottom of an arc that dips between two knots", () => {
    const poses = travelPoses([turn([[0, -60], [1, 60]])]).get("lever")!;
    // A point hanging 10 below the pin is lowest at 0°, which neither knot is.
    expect(Math.min(...poses.map((pose) => zOf(pose, [0, 0, -10])))).toBeCloseTo(-10, 9);
    expect(Math.max(...poses.map((pose) => zOf(pose, [0, 0, -10])))).toBeCloseTo(-5, 9);
  });

  test("steps a turn no wider than 2°, and a slide only at its knots", () => {
    expect(travelPoses([turn([[0, 0], [1, -90]])]).get("lever")!.length).toBe(1 + 1 + 45);
    const drawer: Mechanism = {
      label: "drawer",
      drive: [0, 1],
      moves: [{ body: "drawer", kind: "slide", axis: [1, 0, 0], at: [0, 0, 0], knots: [[0, 0], [0.5, 40], [1, 60]] }],
      failsAt: [],
    };
    expect(travelPoses([drawer]).get("drawer")!.map((pose) => pose[3])).toEqual([0, 0, 40, 60]);
  });

  test("sweeps each mechanism with the others where they start", () => {
    const lid = turn([[0, 0], [1, -4]]);
    const drawer: Mechanism = {
      label: "drawer",
      drive: [0, 1],
      moves: [{ body: "drawer", kind: "slide", axis: [1, 0, 0], at: [0, 0, 0], knots: [[0, 0], [1, 60]] }],
      failsAt: [],
    };
    const travel = travelPoses([lid, drawer]);
    expect(travel.get("lever")!.length).toBe(1 + 1 + 2);
    expect(travel.get("drawer")!.map((pose) => pose[3])).toEqual([0, 0, 60]);
  });
});

describe("slidersOf", () => {
  // Leon's key holder: a lever on a pin pushes a slider up, and each also carries a check of its own.
  const PIN: [number, number, number] = [-13, 0, 5];
  const lever = (degrees: [number, number], verdict: "passed" | "failed" = "passed", at?: number): MotionReport => ({
    check: "",
    verdict,
    body: "lever",
    turn: { axis: [0, 1, 0], at: PIN, degrees },
    ...(at !== undefined && { at_degrees: at }),
    measurements: 1,
  });
  const keyHolder = (motions: MotionReport[], leverKnots: [number, number][] = [[0, 1.23], [1, -46.4]]) => ({
    mechanism: {
      drive: [0, 1] as [number, number],
      joints: [
        { body: "lever", kind: "turn" as const, axis: [0, 1, 0] as [number, number, number], at: PIN, knots: leverKnots },
        { body: "slider", kind: "slide" as const, axis: [0, 0, 1] as [number, number, number], knots: [[0, -1.52], [0.5, 12], [1, 25.4]] as [number, number][] },
      ],
    },
    checks: { verdict: "passed" as const, passed: 3, motions },
  });
  const slide: MotionReport = { check: "", verdict: "passed", body: "slider", slide: { direction: [0, 0, 1], mm: [-1.71, 25.79] }, measurements: 1 };

  test("plays a mechanism and the checks on its bodies on one row, so nothing is posed twice", () => {
    const rows = slidersOf(keyHolder([lever([0, -47.4]), slide, lever([0, 1.93])]));
    expect(rows.length).toBe(1);
    const pose = bodyPoses(rows, [1]).get("lever")!;
    poseAt(rows[0].moves[0], -46.4).forEach((v, i) => expect(pose[i]).toBeCloseTo(v, 12));
  });

  test("marks the row where its joint reaches a failing check's worst pose, once", () => {
    // The axis either way round is the same pin: -y turned +20.0 is y turned -20.0.
    const flipped: MotionReport = { ...lever([0, 47.4], "failed", 20), turn: { axis: [0, -1, 0], at: [-13, 30, 5], degrees: [0, 47.4] } };
    const [row] = slidersOf(keyHolder([lever([0, -47.4], "failed", -20), flipped]));
    expect(row.failsAt.length).toBe(2);
    for (const at of row.failsAt) expect(at).toBeCloseTo(21.23 / 47.63, 12);
  });

  test("leaves a failure unmarked past the joint's travel, or where its law passes the pose twice", () => {
    expect(slidersOf(keyHolder([lever([0, -47.4], "failed", -47)]))[0].failsAt).toEqual([]);
    const thereAndBack: [number, number][] = [[0, 0], [0.5, -40], [1, 0]];
    expect(slidersOf(keyHolder([lever([0, -47.4], "failed", -20)], thereAndBack))[0].failsAt).toEqual([]);
  });

  test("keeps a row for a body the mechanism does not move", () => {
    const lid: MotionReport = { ...lever([0, -170]), body: "lid" };
    expect(slidersOf(keyHolder([lever([0, -47.4]), lid])).map((row) => row.label)).toEqual(["lever", "lid"]);
  });

  test("plays each named movement on a slider of its own, marked only by its own checks", () => {
    const [x, z]: [number, number, number][] = [[1, 0, 0], [0, 0, 1]];
    const press = (name: string, key: string, puck: string) => ({
      name,
      drive: [0, 4] as [number, number],
      joints: [
        { body: puck, kind: "slide" as const, axis: z, knots: [[0, 0], [4, -4]] as [number, number][] },
        { body: key, kind: "turn" as const, axis: x, at: PIN, knots: [[0, 0], [4, 8.8]] as [number, number][] },
      ],
    });
    const rows = slidersOf({
      movements: [press("left key", "key0", "puck0"), press("right key", "key1", "puck1")],
      checks: {
        verdict: "failed",
        passed: 0,
        motions: [
          { check: "", verdict: "failed", body: "key1", turn: { axis: x, at: PIN, degrees: [0, 8.8] }, at_degrees: 4.4, measurements: 1 },
          { ...lever([0, -170]), body: "lid" },
        ],
        mechanism: [
          { check: "", verdict: "failed", kind: "moves", movement: "left key", at_drive: 3, measurements: 1 },
          { check: "", verdict: "passed", kind: "moves", movement: "right key", at_drive: 1, measurements: 1 },
        ],
      },
    });
    expect(rows.map((row) => row.label)).toEqual(["left key", "right key", "lid"]);
    expect(rows.map((row) => row.failsAt)).toEqual([[3], [2], []]);
    expect([...bodyPoses(rows.slice(0, 1), [4]).keys()]).toEqual(["puck0", "key0"]);
  });
});
