import { type Brief } from "./brief";
import { isObject, list, normalize, render, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { describe, motionsThroughFrames, type PrintAxis, type PrintedTogether } from "./build";
import { Frame } from "./frames";
import { Group } from "./group";
import { Shape } from "./shape";

/**
 * What a script may return: one shape, or an object naming each body of a
 * part that stays in several, `return { base, lid }`.
 *
 * - With more to say of the part, its bodies go in `bodies`, and beside it
 *   only `brief` ({@link Brief}), `checks` ({@link Check}) and `mechanism`
 *   ({@link Mechanism}). A saved part may spread its bodies beside those.
 * - An object among the bodies is a group: `{ base, display: { ring, glass } }`.
 *   A group is one row to fold or hide in the window and one name in a check,
 *   and changes nothing built, measured or printed. Group past a dozen bodies,
 *   by what goes together in the hand; groups nest.
 * - A body keeps its own name in a group, `ring`; no name is used twice.
 *
 * @example
 *     const base = box(40, 40, 4).at(0, 0, 2);
 *     const ring = cylinder(12, 4).cut(cylinder(9, 6)).at(0, 0, 8);
 *     const glass = cylinder(8.8, 2).at(0, 0, 8);
 *     return { bodies: { base, display: { ring, glass } }, checks: [{ clear: ["base", "display"], atLeast: 1 }] };
 */
export type Part = Shape | Group | Bodies;

/** @internal The named bodies of a {@link Part}, and the groups of them. */
export interface Bodies {
  [name: string]: Shape | Group | PrintedTogether | Bodies | Brief | Check[] | Mechanism;
}

/**
 * One rule the built part must hold, written as `checks: [...]` beside the
 * bodies. Judged on every build, each failure measured and located.
 *
 * - Before modelling, write the request's numbers as checks: size, holes,
 *   where features sit. `openings` names each hole left unsized.
 * - One head key a check, `clear` to `sameInEvery` below; the rest qualify
 *   it. Held to 0.01 mm.
 * - `clear`, `clearOf`, `moves` and `sameInEvery` take a group.
 * - What goes into a hole that is not round: draw it, by its own sizes, and
 *   check `clear` with `atMost`, or a hole of a wrong shape passes.
 * - evaluate_part reports a failure; export_part and save_project refuse
 *   without `allow_failing: "<reason>"`.
 *
 * @example
 *     // "80 × 50 × 6, four Ø6 holes 10 mm in, a 10 × 8 notch on a long edge"
 *     const at = [[-30, -15], [30, -15], [-30, 15], [30, 15]];
 *     const notch = box(10, 10, 10).at(0, 22, 0).tag("notch");
 *     let plate = box(80, 50, 6).cut(notch);
 *     for (const [x, y] of at) plate = plate.cut(cylinder(3, 10).at(x, y, 0));
 *     return { bodies: { plate }, checks: [
 *       { size: { is: [80, 50, 6] } },
 *       { holes: { diameter: 6, through: true, at } },
 *       { feature: { tag: "notch", size: [10, 8, 6], center: [0, 21, 0] } },
 *     ] };
 *
 * @remarks
 * A check makes the verdict say the part is what was asked, not just that it
 * prints. A request's numbers are the commonest thing a model gets wrong
 * while every other verdict passes: a Ø6 read as a radius, a notch on the
 * short edge (research_notes/hands-on/h2h). A hole is found by its circular rims —
 * the closed circles `role: "hole"` selects — so rims of one diameter on one
 * axis line are one hole while only air stands between them; blind holes from
 * opposite ends are two, `count: 2` or their place twice in `at`. One through
 * a ball or a ridge has no rim, and is found by its walls. `through` tests just
 * past each outermost rim, near the wall, so a counterbore reads as a blind
 * hole above a through one. A hole that is not round is found by its walls too
 * (docs/PERCEPTION.md §54): `across` is what a caliper reads, the least width
 * and the one square to it, so a hexagon is [across flats, across corners]
 * and `at` is the axis of the circle a D-bore is cut from. A Ø10 pocket with
 * crush ribs is still Ø10, so its ribs are said by `bar`: 9.8 between them.
 * `atMost` is measured on cuts square to the hole, wall to wall, and the
 * middle one of nine answers, so a chamfer or a groove over less than half the
 * length is no gap. A rounded corner of the body counts as if it were sharp; a
 * slot or a notch in it is a gap. `feature` reads `tag_extents`: the faces
 * carrying the tag in the finished part, which for a cutter are the walls it
 * cut.
 *
 * A catch is designed to a depth and a seat is an area, so `deeperThan` and
 * `contactAtLeast` are the qualifiers to reach for there: `atLeast` on
 * `interferes` is a shared volume, which 0.002 mm³ along a coin's rim
 * satisfies at a bite of two microns (docs/COIN_HOLDER_REVIEW.md §2.3).
 * Checks are a key of the returned object rather than new globals, so
 * `assert`, `check` and `clear` stay free for a part's own names. The one
 * thing lost is a body named
 * `checks`, refused in a sentence. The kernel already measures every pair
 * and the snapshot already carries size, bed contact, piece count and
 * watertightness; only `wall` costs anything, the thickness sweep at the
 * check's own threshold. docs/COIN_HOLDER_REVIEW.md B2 is why a check lives
 * in the part: a check in a throwaway script is one that stops being re-run.
 */
export interface Check {
  /** Apart by `atLeast` mm. */
  clear?: [string, string];
  /** The two overlap: a catch. */
  interferes?: [string, string];
  /** No gap, no overlap. */
  touching?: [string, string];
  turns?: TurnCheck;
  slides?: SlideCheck;
  /** For a motion: bodies to clear; default all. */
  clearOf?: string | string[];
  /** For a motion: the body to bite into. */
  catches?: string;
  /** Over the {@link Mechanism}, these bodies or "all" stay `atLeast` clear. */
  moves?: "all" | string[];
  /** Over it, the two stay `within` mm of contact. */
  pushes?: [string, string];
  /** Gap or overlap, mm. */
  within?: number;
  /** Nothing thinner than `min` mm. */
  wall?: { min: number };
  /** The part is `is` [x, y, z] mm, or fits in `max`. */
  size?: { is?: number[]; max?: number[] };
  /** Along `axis` (default z): Ø`diameter`, or not round, `across` [least width, width square to it]; one per `at` [x, y]. `bar`: round bar that fits. */
  holes?: { diameter?: number; across?: number[]; bar?: number; count?: number; through?: boolean; at?: number[][]; axis?: "x" | "y" | "z" };
  /** The faces tagged `tag` span `size` centred at `center`; tag the cutter. */
  feature?: { tag: string; size?: number[]; center?: number[] };
  /** Share of footprint on the bed, 0 to 1. */
  standsOn?: { atLeast: number };
  /** Free-standing pieces. */
  bodies?: number;
  /** The mesh closes. */
  watertight?: true;
  /** One shape in every variant, wherever it stands. */
  sameInEvery?: string | string[];
  /** And in one place. */
  inPlace?: true;
  /** Least gap, mm; for `interferes` shared mm³. */
  atLeast?: number;
  /** For `clear`, `touching`: widest gap round a body in its hole, mm. */
  atMost?: number;
  /** For `interferes`, `catches`: least overlap depth, mm. */
  deeperThan?: number;
  /** For `touching`: least shared mm²; a graze is 0. */
  contactAtLeast?: number;
  /** And gap beside it, mm. */
  gapAtLeast?: number;
  /** And the most. */
  gapAtMost?: number;
  /** Beside `wall`: tags left out, or `"feather"`/`"edge"`. */
  ignore?: string[];
  /** For `wall`: only these tags. */
  on?: string[];
  /** Echoed on failure. */
  why?: string;
}

/**
 * A body turned about an axis, for a `turns` check: a print-in-place hinge
 * proven clear at every angle of its swing on the exact solids.
 *
 * - `about` is the axis, `at` a point on it (the pin); right-handed, the
 *   sign `.rotate("x", d)` gives, 0° as drawn, at most one revolution.
 * - Draw the hinge open and flat, the pin of one body through the other's
 *   knuckles with a 0.4 mm gap, and let the check fold it; never draw the
 *   lid shut and `.printedUp()` it.
 * - A lid is two checks: `clearOf` up to where the latch bites, `catches`
 *   with `deeperThan` over the last degrees.
 * - The reply's `checks.motions` has the least clearance and its pose, or
 *   where the bodies first meet.
 *
 * @example
 *     // a box with a lid on a print-in-place hinge, drawn open and flat
 *     const AY = -28;                              // the hinge axis
 *     const AZ = 10.2;
 *     const base = box(60, 40, 10).at(0, 0, 5).cut(box(56, 36, 9).at(0, 0, 6))
 *       .union(cylinder(4, 20).rotate("y", 90).at(0, AY, AZ).cut(cylinder(1.9, 22).rotate("y", 90).at(0, AY, AZ)));
 *     const lid = box(60, 40, 10).at(0, -56, 5).cut(box(56, 36, 9).at(0, -56, 6))
 *       .union(cylinder(4, 18).rotate("y", 90).at(-19.5, AY, AZ), cylinder(4, 18).rotate("y", 90).at(19.5, AY, AZ))
 *       .union(cylinder(1.5, 58).rotate("y", 90).at(0, AY, AZ));
 *     return { bodies: { base, lid }, checks: [
 *       { turns: { body: "lid", about: "x", at: [0, AY, AZ], degrees: [0, -180] }, clearOf: ["base"], atLeast: 0.3 },
 *     ] };
 */
export interface TurnCheck {
  /** The named body that turns. */
  body: string;
  /** The axis: `"x"`, `"-y"`, `"+z"`, a direction `[x, y, z]`, or a frame, a hinge an anchor names: its z through its origin. */
  about: PrintAxis | [number, number, number] | Frame;
  /** A point the axis passes through, mm; left out when `about` is a frame. */
  at?: [number, number, number];
  /** From and to, degrees, in the order the motion runs; 0 is as drawn. */
  degrees: [number, number];
}

/**
 * A body slid along a direction, for a `slides` check: a drawer in its
 * frame, a phone into its sleeve, checked over the whole travel.
 *
 * - `along` is the direction, `mm` the travel from the body as drawn (0).
 * - A `.reference()` body may be the one that slides: "does the phone go
 *   in" is `slides: { body: "phone", ... }, clearOf: ["sleeve"]`.
 * - The reply's `checks.motions` carries the least clearance and where it
 *   is, or where the bodies first meet.
 *
 * @example
 *     const frame = box(60, 80, 40).at(0, 0, 20).cut(box(50, 82, 30).at(0, 0, 20));
 *     const drawer = box(49.4, 70, 29.4).at(0, 0, 20).cut(box(45, 66, 26).at(0, 0, 22));
 *     return { bodies: { frame, drawer }, checks: [
 *       { slides: { body: "drawer", along: "y", mm: [0, 60] }, clearOf: ["frame"], atLeast: 0.25 },
 *     ] };
 */
export interface SlideCheck {
  /** The named body that slides. */
  body: string;
  /** The direction: `"x"`, `"-y"`, `"+z"`, `[x, y, z]`, or a frame, a rail an anchor names: along its z. */
  along: PrintAxis | [number, number, number] | Frame;
  /** From and to, mm along `along`, in the order the motion runs; 0 is as drawn. */
  mm: [number, number];
}

/**
 * Bodies that move together on one drive, as `mechanism: {...}` beside the
 * bodies: a lever pushing a slider.
 *
 * - `drive: [from, to]` is the one input, default [0, 1].
 * - Each other key is a moving body: `turns: { about, at, degrees }` or
 *   `slides: { along, mm }`, as a check writes them.
 * - A law is `[from, to]`, straight in the drive, or a function `t => value`.
 * - `on: "b"` beside a joint moves the body on b; `{ on: "b" }` alone rides b.
 * - Several ways to move are named, a {@link Movement} and a drive each:
 *   `mechanism: { "left key": { key0: {...}, puck0: {...} }, ring: {...} }`.
 * - Check it with `{ moves: "all", atLeast }` and `{ pushes: [a, b], within }`,
 *   each movement by itself.
 *
 * @example
 *     // a lever on a pin pushes a slider along x as it drops 18°
 *     const PIN = [0, 0, 40];
 *     const base = box(90, 30, 4).at(0, 0, 2);
 *     const lever = box(6, 10, 30).at(0, 0, 25);
 *     const slider = box(20, 10, 8).at(13.1, 0, 14);
 *     // how far the lever's lower corner, 3 mm right of the pin and 30 below, has moved in x
 *     const push = (t) => {
 *       const a = (18 * t * Math.PI) / 180;
 *       return 30 * Math.sin(a) + 3 * (Math.cos(a) - 1);
 *     };
 *     return {
 *       bodies: { base, lever, slider },
 *       mechanism: {
 *         lever: { turns: { about: "y", at: PIN, degrees: [0, -18] } },
 *         slider: { slides: { along: "x", mm: push } },
 *       },
 *       checks: [{ moves: "all", atLeast: 0.3 }, { pushes: ["lever", "slider"], within: 0.15 }],
 *     };
 *
 * @remarks
 * No mate solver: a part is drawn as it prints, and a mechanism says how its
 * bodies move from there, as `turns` and `slides` checks do for one body. A
 * range is a ratio, which is what a gear pair or a rack is. A function is
 * sampled into straight pieces within 0.005 of it, in the script, so the
 * kernel certifies the motion it is given rather than one it guesses; the
 * reply says how many knots each law became. Clearance says nothing about
 * jamming.
 */
export interface Mechanism {
  /** The drive's range, which every law reads; default [0, 1]. */
  drive?: [number, number];
  [bodyOrMovement: string]: Joint | Movement | [number, number] | undefined;
}

/**
 * One named movement of a {@link Mechanism}: the bodies one action moves, such
 * as a key, its keel and the switch it presses, on one slider.
 *
 * - The name is what the slider is called: `"left key"`, `lid`.
 * - Keys are a mechanism's own: `drive`, and a {@link Joint} per moving body.
 *   The first joint is what the slider reads, in its degrees or mm.
 * - A body moves in one movement; `on` names a body of the same one.
 *
 * @example
 *     // two keys on one pin, each pressing its own switch 3 mm: one movement a key
 *     const PIN = [0, 20, 10];
 *     const base = box(50, 60, 4).at(0, 0, 2);
 *     const key = (x) => box(20, 40, 3).at(x, 0, 14);
 *     const puck = (x) => box(6, 6, 4).at(x, -14, 10);
 *     // the pin is 34 mm behind the switches
 *     const tilt = (mm) => (Math.asin(mm / 34) * 180) / Math.PI;
 *     const press = (keyName, puckName) => ({
 *       drive: [0, 3],
 *       [puckName]: { slides: { along: "-z", mm: [0, 3] } },
 *       [keyName]: { turns: { about: "x", at: PIN, degrees: tilt } },
 *     });
 *     return {
 *       bodies: { base, left: key(-12), right: key(12), leftPuck: puck(-12), rightPuck: puck(12) },
 *       mechanism: { "left key": press("left", "leftPuck"), "right key": press("right", "rightPuck") },
 *       checks: [{ moves: ["left", "right"], atLeast: 0.2 }],
 *     };
 */
export interface Movement {
  /** The drive's range, which every law reads; default [0, 1]. */
  drive?: [number, number];
  [body: string]: Joint | [number, number] | undefined;
}

/** How one body of a {@link Mechanism} or a {@link Movement} moves with the drive. */
export interface Joint {
  /** A turn about an axis through `at`, `degrees` from as drawn. */
  turns?: { about: PrintAxis | [number, number, number] | Frame; at?: [number, number, number]; degrees: Law };
  /** A slide along a direction, `mm` from as drawn; a frame slides along its z. */
  slides?: { along: PrintAxis | [number, number, number] | Frame; mm: Law };
  /** The body this one is carried by: its joint moves with that body's. */
  on?: string;
}

/** A joint's value against the drive: from and to, straight, or a function of the drive. */
export type Law = [number, number] | ((t: number) => number);

/** @internal A {@link Mechanism} on one drive, or a {@link Movement} by its name, as the graph carries it: every law as knots. */
export interface GraphMechanism {
  name?: string;
  drive: [number, number];
  joints: GraphJoint[];
}

/** @internal One joint, its law as `[t, value]` knots, straight between them. */
export interface GraphJoint {
  body: string;
  turns?: { about: PrintAxis | [number, number, number]; at: [number, number, number] };
  slides?: { along: PrintAxis | [number, number, number] };
  on?: string;
  knots?: [number, number][];
}

const JOINT_KEYS = ["turns", "slides", "on"];

const JOINT_SYNONYMS: Record<string, string> = {
  turn: "turns",
  rotate: "turns",
  rotates: "turns",
  hinge: "turns",
  swings: "turns",
  slide: "slides",
  translate: "slides",
  translates: "slides",
  moves: "slides",
  parent: "on",
  rides: "on",
  follows: "on",
  with: "on",
  attached: "on",
};

const DRIVE_SYNONYMS = ["input", "range", "t", "travel"];

/** How close a sampled law stays to its function, in degrees or mm. */
const LAW_TOLERANCE = 0.005;

/** The most straight pieces one law becomes. */
const LAW_PIECES = 1024;

/** The names a check may use: the part's bodies, and what is under each name that stands for several of them. */
export interface BodyNames {
  bodies: string[];
  several: Map<string, string[]>;
}

const quoted = (names: Iterable<string>) => list([...names].map((name) => `"${name}"`));

/** Why `name` is not one body of the part, or `undefined` when it is; `reads` says what wanted one. */
function notOneBody(name: string, names: BodyNames, reads: string): string | undefined {
  if (names.bodies.includes(name)) return undefined;
  const members = names.several.get(name);
  if (members) return `${reads}, and "${name}" is a group; name one of ${quoted(members)}`;
  return `names a body "${name}" the returned object does not have; its bodies are ${quoted(names.bodies)}${names.several.size ? `, in the groups ${quoted(names.several.keys())}` : ""}`;
}

/** @internal What a `mechanism` becomes on the graph: one unnamed, or each named movement. */
export interface GraphMovements {
  mechanism?: GraphMechanism;
  movements?: GraphMechanism[];
}

const MECHANISM_FORM = 'mechanism: { lever: { turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] } } }';

/** The `mechanism` of a returned object, validated and sampled; nothing when there is none. */
function mechanismOf(root: Record<string, unknown>, names: BodyNames): GraphMovements {
  if (!("mechanism" in root)) return {};
  const declared = root.mechanism;
  if (declared instanceof Shape) {
    throw new Error('a body cannot be named "mechanism": that key says how the bodies move (read_docs dsl, Mechanism); rename the body');
  }
  if (!isObject(declared)) throw new Error(`mechanism is ${describe(declared)}, not an object naming each moving body: ${MECHANISM_FORM}`);
  const movements = Object.entries(declared).filter(([, value]) => isMovement(value, names));
  if (movements.length === 0) return { mechanism: movementOf(declared, "mechanism", names) };
  const loose = Object.keys(declared).filter((key) => !movements.some(([name]) => name === key));
  if (loose.length > 0) {
    const [first] = movements;
    const driven = loose.length === 1 && loose[0] === "drive";
    throw new Error(
      driven
        ? `mechanism.drive stands beside named movements, and each of them has a drive of its own; write it inside: { ${render(first[0])}: { drive: ${render(declared.drive)}, ... } }`
        : `mechanism names movements (${quoted(movements.map(([name]) => name))}) and moves ${quoted(loose)} beside them; ` +
          `put every joint in a movement, { ${render(first[0])}: { ${loose[0]}: {...} } }, or name none`,
    );
  }
  const read = movements.map(([name, movement]) => ({ name, ...movementOf(movement as Record<string, unknown>, memberOf("mechanism", name), names) }));
  refuseSharedBodies(read);
  return { movements: read };
}

/** Whether a value under `mechanism` is a movement holding joints, where a joint would say how one body moves. */
function isMovement(value: unknown, names: BodyNames): boolean {
  if (!isObject(value) || value instanceof Shape) return false;
  const keys = Object.keys(value).filter((key) => key !== "drive");
  if (keys.length === 0 || keys.some((key) => JOINT_KEYS.includes(key))) return false;
  if (keys.some((key) => names.bodies.includes(key) || names.several.has(key))) return true;
  // No body by any of these names: a misspelled body still holds a joint, a misspelled joint does not.
  return keys.some((key) => isObject(value[key]) && JOINT_KEYS.some((joint) => joint in (value[key] as object)));
}

/** `mechanism.lid`, or `mechanism["left key"]` for a name that is not a word. */
const memberOf = (holder: string, name: string) => (/^[\p{L}_$][\p{L}\p{N}_$]*$/u.test(name) ? `${holder}.${name}` : `${holder}[${JSON.stringify(name)}]`);

/** Each movement is checked with everything else as drawn, so a body two of them move would have no pose that is checked for both. */
function refuseSharedBodies(movements: GraphMechanism[]): void {
  const movedBy = new Map<string, string>();
  for (const { name, joints } of movements) {
    for (const { body } of joints) {
      const other = movedBy.get(body);
      if (other !== undefined) {
        throw new Error(
          `"${body}" moves in both ${render(other)} and ${render(name)}; a body moves in one movement, since each is checked with the rest of the part as drawn. ` +
            `Leave it out of one, or make the two one movement on one drive`,
        );
      }
      movedBy.set(body, name!);
    }
  }
}

/** The bodies that move on one drive: a whole `mechanism`, or one of its named movements; `at` is where it is written. */
function movementOf(declared: Record<string, unknown>, at: string, names: BodyNames): GraphMechanism {
  let drive: [number, number] = [0, 1];
  const joints: GraphJoint[] = [];
  const read: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(declared)) {
    if (key === "drive") {
      if (!Array.isArray(value) || value.length !== 2 || !value.every((v) => typeof v === "number" && Number.isFinite(v)) || !(value[0] < value[1])) {
        throw new Error(`${at}.drive is the drive's range, low to high, such as [0, 1] or [0, 28], not ${render(value)}`);
      }
      drive = value as [number, number];
      continue;
    }
    if (DRIVE_SYNONYMS.includes(normalize(key))) throw new Error(`${at} has no key "${key}"; the drive's range is drive: ${render(value)}`);
    const wrong = notOneBody(key, names, 'moves one body by each key, the rest of a group riding on it as { on: "<that body>" }');
    if (wrong) throw new Error(`${at} ${wrong}`);
    const joint = motionsThroughFrames(value, memberOf(at, key));
    read[key] = joint;
    joints.push(jointOf(key, joint, names.bodies, memberOf(at, key)));
  }
  if (joints.length === 0) throw new Error(`${at} moves no body; name each one that moves and how: ${MECHANISM_FORM}`);
  return { drive, joints: joints.map((joint) => sampled(joint, read[joint.body] as Record<string, unknown>, drive, memberOf(at, joint.body))) };
}

/** One body's joint, its keys and shape checked; laws still as written until {@link sampled}. */
function jointOf(body: string, value: unknown, bodies: string[], at: string): GraphJoint {
  const turnForm = 'turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] }';
  const slideForm = 'slides: { along: "x", mm: [0, 12] }';
  if (!isObject(value) || value instanceof Shape) {
    throw new Error(`${at} is ${describe(value)}, not a joint such as { ${turnForm} } or { on: "lift" }`);
  }
  const named = unknownKeys(value, JOINT_KEYS, (key, v) => {
    const synonym = JOINT_SYNONYMS[normalize(key)];
    return synonym === undefined ? undefined : spelled(synonym, v);
  });
  if (named) throw new Error(`${at} ${named}; a joint's keys are ${list(JOINT_KEYS)}`);
  if (value.turns !== undefined && value.slides !== undefined) {
    throw new Error(`${at} both turns and slides; a joint is one of them — carry a second motion on another body with on`);
  }
  if (value.on !== undefined && (typeof value.on !== "string" || !bodies.includes(value.on) || value.on === body)) {
    throw new Error(`${at}.on names the body that carries this one, another of ${list(bodies.filter((n) => n !== body).map((n) => `"${n}"`))}, not ${render(value.on)}`);
  }
  if (value.turns === undefined && value.slides === undefined && value.on === undefined) {
    throw new Error(`${at} says nothing about how it moves; give it ${turnForm}, ${slideForm}, or on: "<the body that carries it>"`);
  }
  const isNumbers = (v: unknown, n: number) => Array.isArray(v) && v.length === n && v.every((x) => typeof x === "number" && Number.isFinite(x));
  const isDirection = (v: unknown) => (typeof v === "string" && v.length > 0) || isNumbers(v, 3);
  const isLaw = (v: unknown) => typeof v === "function" || isNumbers(v, 2);
  const joint: GraphJoint = { body, ...(typeof value.on === "string" && { on: value.on }) };
  if (value.turns !== undefined) {
    const turn = value.turns;
    if (!isObject(turn) || !isDirection(turn.about) || !isNumbers(turn.at, 3) || !isLaw(turn.degrees)) {
      throw new Error(`${at}.turns is ${turnForm}: an axis, a point on it, and degrees as [from, to] or a function of the drive, not ${render(turn)}`);
    }
    joint.turns = { about: turn.about as PrintAxis, at: turn.at as [number, number, number] };
  }
  if (value.slides !== undefined) {
    const slide = value.slides;
    if (!isObject(slide) || !isDirection(slide.along) || !isLaw(slide.mm)) {
      throw new Error(`${at}.slides is ${slideForm}: a direction, and mm as [from, to] or a function of the drive, not ${render(slide)}`);
    }
    joint.slides = { along: slide.along as PrintAxis };
  }
  return joint;
}

/** A joint with its law as knots: a range is two, a function as many as stay within {@link LAW_TOLERANCE} of it. */
function sampled(joint: GraphJoint, written: Record<string, unknown>, drive: [number, number], at: string): GraphJoint {
  const motion = (written.turns ?? written.slides) as Record<string, unknown> | undefined;
  if (motion === undefined) return joint;
  const law = (motion.degrees ?? motion.mm) as Law;
  const unit = written.turns !== undefined ? "degrees" : "mm";
  const knots = knotsOf(law, drive, `${at}.${written.turns !== undefined ? "turns.degrees" : "slides.mm"}`, unit);
  if (knots.every(([, v]) => v === knots[0][1])) {
    throw new Error(
      `${at} never moves: its law is ${knots[0][1]} ${unit} all along the drive; ` +
        `a body that only rides another is { on: "<that body>" }, and one that stays still is left out of the mechanism`,
    );
  }
  return { ...joint, knots };
}

/** A law as `[t, value]` knots over the drive, straight between them. */
function knotsOf(law: Law, drive: [number, number], at: string, unit = "mm"): [number, number][] {
  if (typeof law !== "function") return [[drive[0], law[0]], [drive[1], law[1]]];
  const value = (t: number) => {
    const v = law(t);
    if (typeof v !== "number" || !Number.isFinite(v)) {
      throw new Error(`${at} gave ${typeof v === "number" ? String(v) : render(v)} at drive ${t}; a law is a function of the drive that returns ${unit}, a finite number`);
    }
    return v;
  };
  const knots: [number, number][] = [];
  const straight = (t0: number, v0: number, t1: number, v1: number, depth: number) => {
    // Three points inside each piece, so a bump between two knots is not missed.
    const inside = [0.25, 0.5, 0.75].map((f) => {
      const t = t0 + (t1 - t0) * f;
      return { t, off: Math.abs(value(t) - (v0 + (v1 - v0) * f)) };
    });
    if (depth < 20 && inside.some(({ off }) => off > LAW_TOLERANCE)) {
      const tm = (t0 + t1) / 2;
      const vm = value(tm);
      straight(t0, v0, tm, vm, depth + 1);
      straight(tm, vm, t1, v1, depth + 1);
      return;
    }
    if (knots.length > LAW_PIECES) {
      throw new Error(
        `${at} needs more than ${LAW_PIECES} straight pieces to stay within ${LAW_TOLERANCE} ${unit} of the function; ` +
          "smooth the law, or write it as [from, to] if it is a ratio",
      );
    }
    knots.push([t1, v1]);
  };
  const start = 16;
  let t0 = drive[0];
  let v0 = value(t0);
  knots.push([t0, v0]);
  for (let i = 1; i <= start; i++) {
    const t1 = drive[0] + ((drive[1] - drive[0]) * i) / start;
    const v1 = value(t1);
    straight(t0, v0, t1, v1, 0);
    t0 = t1;
    v0 = v1;
  }
  return knots;
}

/** The keys a check may carry, and the key an author might write for one. */
const CHECK_KEYS = ["clear", "interferes", "touching", "turns", "slides", "moves", "pushes", "wall", "size", "holes", "feature", "standsOn", "bodies", "watertight", "sameInEvery", "clearOf", "catches", "atLeast", "atMost", "deeperThan", "contactAtLeast", "gapAtLeast", "gapAtMost", "within", "ignore", "on", "inPlace", "why"];

const CHECK_HEADS = CHECK_KEYS.slice(0, 15);

/** What goes inside each check whose value is an object of its own; every other key of a check goes beside it. */
const KEYS_INSIDE: Record<string, string[]> = {
  wall: ["min"],
  size: ["is", "max"],
  holes: ["diameter", "across", "bar", "count", "through", "at", "axis"],
  feature: ["tag", "size", "center"],
  standsOn: ["atLeast"],
};

const CHECK_SYNONYMS: Record<string, string> = {
  turn: "turns",
  rotate: "turns",
  rotates: "turns",
  swing: "turns",
  swings: "turns",
  hinge: "turns",
  hinges: "turns",
  slide: "slides",
  translate: "slides",
  translates: "slides",
  moving: "moves",
  during: "moves",
  motion: "moves",
  push: "pushes",
  pushing: "pushes",
  drives: "pushes",
  contacts: "pushes",
  tolerance: "within",
  clears: "clearOf",
  avoids: "clearOf",
  against: "clearOf",
  latches: "catches",
  holds: "catches",
  snaps: "catches",
  depth: "deeperThan",
  depthmm: "deeperThan",
  deeper: "deeperThan",
  bite: "deeperThan",
  contact: "contactAtLeast",
  contactmm2: "contactAtLeast",
  clearance: "atLeast",
  clearancemm: "atLeast",
  gap: "atLeast",
  min: "atLeast",
  minimum: "atLeast",
  loosest: "atMost",
  widest: "atMost",
  max: "atMost",
  maximum: "atMost",
  thickness: "wall",
  thin: "wall",
  wallthickness: "wall",
  interfere: "interferes",
  interference: "interferes",
  overlap: "interferes",
  overlaps: "interferes",
  touch: "touching",
  touches: "touching",
  envelope: "size",
  fits: "size",
  dimensions: "size",
  hole: "holes",
  bore: "holes",
  bores: "holes",
  tag: "feature",
  tagextent: "feature",
  stands: "standsOn",
  footprint: "standsOn",
  bed: "standsOn",
  reason: "why",
  because: "why",
  except: "ignore",
  only: "on",
  same: "sameInEvery",
  sameineveryvariant: "sameInEvery",
  invariant: "sameInEvery",
};

/**
 * Why a check cannot be read, naming what to write instead, or `undefined`
 * when it can. The shape only — which bodies exist is checked by `build`,
 * and the numbers by the host (`Check::validate` in `parcad-core`).
 */
function checkShapeError(check: unknown, index: number): string | undefined {
  const at = `check ${index + 1}`;
  if (!isObject(check)) {
    return `${at} is ${Array.isArray(check) ? "an array" : `a ${typeof check}`}, not an object such as { clear: ["top", "stacks"], atLeast: 0.2 }`;
  }
  const named = unknownKeys(check, CHECK_KEYS, (key, value) => {
    const normal = key.replace(/[_\- ]/g, "").toLowerCase();
    const own = CHECK_KEYS.find((known) => known.toLowerCase() === normal);
    if (own !== undefined) return spelled(own, value);
    const synonym = CHECK_SYNONYMS[normal];
    return synonym === undefined ? undefined : spelled(synonym, value);
  });
  if (named) return `${at} ${named}. A check's keys are ${list(CHECK_KEYS)}.`;
  const heads = CHECK_HEADS.filter((key) => check[key] !== undefined);
  if (heads.length === 0) return `${at} names nothing to check; one of ${list(CHECK_HEADS)} says what it reads.`;
  if (heads.length > 1) return `${at} carries ${list(heads)} at once; a check reads one thing, so write one check per key.`;
  const inside = keyInsideError(check, heads[0]);
  if (inside !== undefined) return `${at}: ${inside}`;
  for (const key of ["clear", "interferes", "touching"]) {
    const pair = check[key];
    if (pair === undefined) continue;
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((name) => typeof name === "string")) {
      return `${at}: ${key} is a pair of body names, e.g. ${key}: ["top", "stacks"], not ${render(pair)}.`;
    }
  }
  const motion = motionShapeError(check, at);
  if (motion !== undefined) return motion;
  if (check.moves !== undefined && check.moves !== "all" && !(Array.isArray(check.moves) && check.moves.length > 0 && check.moves.every((name) => typeof name === "string"))) {
    return `${at}: moves is "all" or a list of the bodies to watch, e.g. moves: ["lever"], not ${render(check.moves)}.`;
  }
  if (check.pushes !== undefined) {
    const pair = check.pushes;
    if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((name) => typeof name === "string")) {
      return `${at}: pushes is the pair of bodies in contact, the one that pushes first, e.g. pushes: ["lever", "slider"], not ${render(pair)}.`;
    }
    if (typeof check.within !== "number" || !(check.within >= 0)) {
      return `${at}: a pushes check says how far the two may open apart or overlap: within: 0.15 (mm).`;
    }
  }
  const same = check.sameInEvery;
  if (same !== undefined && !(typeof same === "string" && same.trim()) && !(Array.isArray(same) && same.length > 0 && same.every((name) => typeof name === "string"))) {
    return `${at}: sameInEvery is a body name or a list of them, e.g. sameInEvery: ["motor"], not ${render(same)}.`;
  }
  if (check.inPlace !== undefined && (same === undefined || check.inPlace !== true)) {
    return `${at}: inPlace: true goes beside sameInEvery, for bodies that stand in the same place in every variant too.`;
  }
  return undefined;
}

/** Why a key inside `head` cannot stay there: it goes beside, `{ wall: { min: 1 }, ignore: ["edge"] }`, or is none of its keys. */
function keyInsideError(check: Record<string, unknown>, head: string): string | undefined {
  const own = KEYS_INSIDE[head];
  const value = check[head];
  if (own === undefined || !isObject(value)) return undefined;
  const misplaced = Object.keys(value).find((key) => !own.includes(key) && CHECK_KEYS.includes(key) && !CHECK_HEADS.includes(key));
  if (misplaced === undefined) {
    const named = unknownKeys(value, own, (key, given) => (head === "holes" && ["along", "direction", "about"].includes(normalize(key)) ? spelled("axis", given) : undefined));
    return named && `${head} ${named}; its keys are ${list(own)}.`;
  }
  const kept = own.filter((key) => key in value).map((key) => `${key}: ${render(value[key])}`);
  return `${misplaced} goes beside ${head}, not inside it: { ${head}: { ${kept.join(", ")} }, ${misplaced}: ${render(value[misplaced])} }.`;
}

/** Why a `turns` or `slides` check cannot be read, naming the shape to write. */
function motionShapeError(check: Record<string, unknown>, at: string): string | undefined {
  const turnForm = 'turns: { body: "lid", about: "x", at: [0, -28, 16.2], degrees: [0, -170] }';
  const slideForm = 'slides: { body: "drawer", along: "y", mm: [0, 60] }';
  const isNumbers = (v: unknown, n: number) => Array.isArray(v) && v.length === n && v.every((x) => typeof x === "number" && Number.isFinite(x));
  const isDirection = (v: unknown) => (typeof v === "string" && v.length > 0) || isNumbers(v, 3);
  for (const [key, form, direction, range, unit] of [
    ["turns", turnForm, "about", "degrees", "degrees"],
    ["slides", slideForm, "along", "mm", "mm"],
  ] as const) {
    const motion = check[key];
    if (motion === undefined) continue;
    if (!isObject(motion)) return `${at}: ${key} is an object naming the body and its motion — ${form} — not ${render(motion)}.`;
    const userKeys = key === "turns" ? ["body", "about", "at", "degrees"] : ["body", "along", "mm"];
    const unknown = Object.keys(motion).filter((k) => k !== "frame" && !userKeys.includes(k));
    if (unknown.length > 0) return `${at}: ${key} has no key ${list(unknown.map((k) => `"${k}"`))}; its keys are ${list(userKeys)} — ${form}.`;
    if (typeof motion.body !== "string" || !motion.body.trim()) return `${at}: ${key}.body is the name of the body that moves, as the returned object names it — ${form}.`;
    const hasFrame = isObject(motion.frame) && typeof motion.frame.kind === "string";
    if (!hasFrame) {
      if (!isDirection(motion[direction])) return `${at}: ${key}.${direction} is an axis — "x", "-y", "+z" — or a direction [x, y, z], not ${render(motion[direction])}.`;
      if (key === "turns" && !isNumbers(motion.at, 3)) return `${at}: turns.at is a point on the axis, [x, y, z] in mm — where the pin is — not ${render(motion.at)}.`;
    }
    if (!isNumbers(motion[range], 2)) return `${at}: ${key}.${range} is [from, to] in ${unit}, from the body as drawn at 0, not ${render(motion[range])}.`;
  }
  const clearOf = check.clearOf;
  if (clearOf !== undefined && typeof clearOf !== "string" && !(Array.isArray(clearOf) && clearOf.every((n) => typeof n === "string"))) {
    return `${at}: clearOf is a body name or a list of them, e.g. clearOf: ["base"], not ${render(clearOf)}.`;
  }
  if (check.catches !== undefined && typeof check.catches !== "string") {
    return `${at}: catches is the name of the one body the moving one must bite into, e.g. catches: "base", not ${render(check.catches)}.`;
  }
  return undefined;
}

/** The bodies a `sameInEvery` check names. */
function sameBodies(check: Record<string, unknown>): string[] {
  const same = check.sameInEvery;
  return typeof same === "string" ? [same] : Array.isArray(same) ? (same as string[]) : [];
}

/**
 * `checks` less its `sameInEvery` ones, which no single build can judge: they
 * go to the host beside the graph, with the variants they compare.
 */
function judgedInOneBuild(checks: Check[], names: BodyNames): Check[] | undefined {
  const across = checks.filter((check) => check.sameInEvery !== undefined);
  if (across.length === 0) return checks;
  if (!runState.declaredVariants) {
    throw new Error(
      `check ${checks.indexOf(across[0]) + 1}: sameInEvery compares the part's variants, and this part declares none; ` +
        "declare them beside its parameters, partParams({ width: 80 }, { variants: { small: { width: 50 } } }), or leave the check out",
    );
  }
  runState.declaredVariants.same_in_every = across.flatMap((check) =>
    [...new Set(sameBodies(check as Record<string, unknown>).flatMap((name) => (names.bodies.includes(name) ? [name] : names.several.get(name) ?? [name])))].map((body) => ({ body, in_place: check.inPlace === true, ...(check.why !== undefined && { why: check.why }) })),
  );
  const rest = checks.filter((check) => check.sameInEvery === undefined);
  return rest.length ? rest : undefined;
}

const asList = (names: unknown): string[] => (Array.isArray(names) ? (names as string[]) : typeof names === "string" ? [names] : []);

/** Why the names in a check are not the part's, or `undefined` when they are. A body wins over the `printedTogether` it is in. */
function checkNamesError(check: Record<string, unknown>, index: number, names: BodyNames): string | undefined {
  const single: [string, string[]][] = [
    ...["interferes", "touching", "pushes", "catches"].map((key): [string, string[]] => [`${key} reads one body against another`, asList(check[key])]),
    ...["turns", "slides"].map((key): [string, string[]] => [`${key} moves one body`, isObject(check[key]) ? asList(check[key].body) : []]),
  ];
  for (const [reads, named] of single) {
    const wrong = named.map((name) => notOneBody(name, names, reads)).find((why) => why !== undefined);
    if (wrong) return `check ${index + 1} ${wrong}`;
  }
  const many = [...asList(check.clear), ...asList(check.clearOf), ...(check.moves === "all" ? [] : asList(check.moves)), ...sameBodies(check)];
  const unknown = many.find((name) => !names.bodies.includes(name) && !names.several.has(name));
  return unknown === undefined ? undefined : `check ${index + 1} ${notOneBody(unknown, names, "")}`;
}

export { checkNamesError, checkShapeError, judgedInOneBuild, mechanismOf };
