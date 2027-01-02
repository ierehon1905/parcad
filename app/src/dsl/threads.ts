import { isObject, list, normalize, spelled, unknownKeys } from "../selectors";
import { OVERSHOOT_MM, askHole, callOf, drawnAsHole, fastener, holeName, nearestMicron, readHoleName, sidewaysHint, standardHole, threadDiameter, threadOf, type HoleKind } from "./holes";
import { box, cone, cylinder, union } from "./primitives";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { text } from "./text";

/** What {@link holeCoupon} takes. */
export interface HoleCouponOptions {
  /** The holes to try, by name: "M2 self-tap", "M2 free", "M3 counterbore". */
  fits: string[];
  /** mm between one trial and the next: 0.1, the ±0.05 a pilot is held to. */
  step?: number;
  /** How far under the standard's diameter the first trial is, mm: 0. */
  below?: number;
  /** How far over it the last is, mm: 0.6. */
  above?: number;
  /** Also a row of each lying on its side, axis on the bed: true without it. */
  sideways?: boolean;
}

const COUPON_KEYS = ["fits", "step", "below", "above", "sideways"];

/**
 * How far past the standard's size a coupon goes, mm. Printers were measured
 * to take up to 0.47 off a hole (Popescu et al., 2023), and the widest pilot
 * Bambu Lab publishes over EJOT's ABS rule is 0.6: 3.00 for a BT3
 * self-tapping screw in PLA.
 */
const COUPON_ABOVE_MM = 0.6;

/** Between trials, mm: the nearest is then within the ±0.05 mm EJOT holds a pilot to (Böllhoff 8705, DELTA PT). */
const COUPON_STEP_MM = 0.1;

/** Most trials a coupon row takes: past this it is too long to print beside a part. */
const COUPON_MOST_TRIALS = 15;

/**
 * A test plate for the user to print: a row of trial holes for each hole
 * named, each a step wider, its drawn diameter engraved under it.
 *
 * - Trials run from the standard's diameter less `below` (0) to it plus
 *   `above` (0.6), `step` (0.1) apart, each measured on the built part.
 * - A second row lies on its side, axis along the bed, since such holes
 *   print another size; `sideways: false` leaves it out.
 * - The user prints it with their parts' profile, tries the real screw and
 *   says which number worked: state it in the part's `brief: { holeFits: {
 *   "M2 self-tap": { diameter, because } } }`, the side row's as "M2 self-tap
 *   sideways". Never pick one for them.
 *
 * @example return holeCoupon({ fits: ["M2 self-tap", "M3 free"] });
 *
 * @remarks
 * Each engraved glyph costs the kernel time to cut and measure, so a number
 * serves the upright and the side trial of its column, and a name its hole:
 * three holes build in about 12 s. The side row is round: a part that points
 * its sideways holes with `teardropHoles` prints them another way, and its
 * coupon would need the same trick.
 */
export function holeCoupon(options: HoleCouponOptions): Shape {
  if (!isObject(options)) throw new Error(`holeCoupon takes { fits: ["M2 self-tap", "M3 free"] }; got ${describeArgument(options)}`);
  const named = unknownKeys(options, COUPON_KEYS, (key, value) =>
    ["holes", "kinds", "names", "sizes"].includes(normalize(key)) ? spelled("fits", value) : sidewaysHint("holeCoupon")(key),
  );
  if (named) throw new Error(`holeCoupon's options ${named}; it takes ${list(COUPON_KEYS)}`);
  const { step = COUPON_STEP_MM, below = 0, above = COUPON_ABOVE_MM, sideways = true } = options;
  if (!Array.isArray(options.fits) || options.fits.length === 0) {
    throw new Error(`holeCoupon's fits names the holes to try, ["M2 self-tap", "M3 free"]; got ${describeArgument(options.fits)}`);
  }
  for (const [key, value] of [["step", step], ["below", below], ["above", above]] as const) {
    if (!(typeof value === "number" && Number.isFinite(value) && value >= 0 && (key !== "step" || value > 0))) {
      throw new Error(`holeCoupon's ${key} is mm${key === "step" ? ", above zero" : ", 0 or more"}; got ${describeArgument(value)}`);
    }
  }
  if (typeof sideways !== "boolean") throw new Error(`holeCoupon's sideways is true or false; got ${describeArgument(sideways)}`);
  const trials = Math.floor(nearestMicron((below + above) / step)) + 1;
  if (trials > COUPON_MOST_TRIALS) {
    throw new Error(`holeCoupon would draw ${trials} trials a row; at most ${COUPON_MOST_TRIALS}: a larger step, ${nearestMicron((below + above) / (COUPON_MOST_TRIALS - 1))}, keeps the range`);
  }
  const holes = options.fits.map((written) => {
    const hole = readHoleName(written);
    if (hole.sideways) {
      throw new Error(`holeCoupon's fits names "${written}"; name the upright hole, "${holeName(hole.thread, hole.kind)}", and the coupon adds its row on its side`);
    }
    const { nominal, standard } = standardHole(hole.thread, hole.kind);
    const sizes = Array.from({ length: trials }, (_, i) => nearestMicron(nominal - below + i * step));
    if (sizes[0] <= 0) throw new Error(`holeCoupon's first ${hole.name} trial would be Ø${sizes[0]}; a smaller below keeps it above zero`);
    return { ...hole, nominal, standard, sizes };
  });
  const names = holes.map((h) => h.name);
  const twice = names.find((name, i) => names.indexOf(name) !== i);
  if (twice) throw new Error(`holeCoupon's fits names ${twice} twice; name each hole once`);

  return couponPlate(holes, sideways);
}

/**
 * The coupon's plate: for each hole its name, a row of trials upright through
 * the plate, their drawn diameters, and the same trials on their side through
 * a rib behind them, column for column under the same numbers.
 */
function couponPlate(
  holes: { thread: string; kind: HoleKind; name: string; nominal: number; standard: string; sizes: number[] }[],
  withSideRows: boolean,
): Shape {
  // Each engraved glyph costs the kernel tens of milliseconds to cut and
  // measure, so a number serves both rows of its column and a name its hole.
  const NUMBER_MM = 3;
  const NAME_MM = 3;
  const ENGRAVED_MM = 0.6;
  const MARGIN_MM = 4;
  const GAP_MM = 2;
  const widest = Math.max(...holes.flatMap((h) => h.sizes));
  // Wide enough that one column's number never runs into the next.
  const pitch = Math.max(widest + 4, 12);
  const columns = holes[0].sizes.length;
  const width = columns * pitch + 2 * MARGIN_MM;
  const thickness = Math.min(8, Math.max(4, Math.ceil(2 * Math.max(...holes.map((h) => threadDiameter(h.thread))))));
  const ribThickness = (thread: string) => Math.max(2 * threadDiameter(thread), 5);
  const sideBand = (hole: (typeof holes)[number]) => (withSideRows ? Math.max(Math.max(...hole.sizes), ribThickness(hole.thread)) + GAP_MM : 0);
  const block = (hole: (typeof holes)[number]) => NAME_MM + GAP_MM + Math.max(...hole.sizes) + GAP_MM + NUMBER_MM + GAP_MM + sideBand(hole) + 2 * GAP_MM;
  const depth = holes.reduce((sum, hole) => sum + block(hole), 0) + 2 * MARGIN_MM - 2 * GAP_MM;
  let plate: Shape = box(width, depth, thickness).at(0, -depth / 2, thickness / 2);
  const cutters: Shape[] = [];
  const engraved = (words: string, size: number, x: number, y: number) => text(words, size, 2 * ENGRAVED_MM).at(x, y, thickness);
  const columnX = (column: number) => -width / 2 + MARGIN_MM + pitch * (column + 0.5);
  const trial = (hole: (typeof holes)[number], size: number, sideways: boolean, through: number) => {
    const ask = askHole(
      { hole: holeName(hole.thread, hole.kind, sideways), nominal: hole.nominal, standard: hole.standard, drawn: size, from: "coupon" },
      { asNumber: false },
    );
    return couponTrial(hole.kind, hole.thread, size, through, ask);
  };
  let y = -MARGIN_MM;
  for (const hole of holes) {
    cutters.push(engraved(hole.name, NAME_MM, 0, y - NAME_MM / 2));
    y -= NAME_MM + GAP_MM;
    const across = Math.max(...hole.sizes);
    const uprightY = y - across / 2;
    hole.sizes.forEach((size, column) => cutters.push(trial(hole, size, false, thickness).at(columnX(column), uprightY, thickness)));
    y -= across + GAP_MM;
    hole.sizes.forEach((size, column) => cutters.push(engraved(size.toFixed(2), NUMBER_MM, columnX(column), y - NUMBER_MM / 2)));
    y -= NUMBER_MM + GAP_MM;
    if (withSideRows) {
      const ribT = ribThickness(hole.thread);
      const wall = Math.max(1.6, 0.6 * threadDiameter(hole.thread));
      const ribH = across + 2 * wall;
      const band = sideBand(hole) - GAP_MM;
      const ribY = y - band / 2;
      plate = plate.union(box(width - 2 * MARGIN_MM, ribT, ribH).at(0, ribY, thickness + ribH / 2));
      // On its side a trial enters the rib's front face and runs out of its back.
      hole.sizes.forEach((size, column) =>
        cutters.push(trial(hole, size, true, ribT).rotate("x", 90).at(columnX(column), ribY - ribT / 2, thickness + wall + across / 2)),
      );
      y -= band + GAP_MM;
    }
    y -= 2 * GAP_MM;
  }
  return plate.cut(...cutters);
}

/**
 * One trial hole along Z, entering at z = 0 going down through `through` mm
 * of material: the trial diameter marked as the hole, and for a head's
 * recess the screw's own clearance under it.
 */
function couponTrial(kind: HoleKind, thread: string, trial: number, through: number, ask: number): Shape {
  const over = 0.5;
  const length = through + 2 * over;
  const bore = (diameter: number) => cylinder(diameter / 2, length).at(0, 0, over - length / 2);
  if (kind === "counterbore") {
    const recessDepth = threadDiameter(thread);
    const recess = drawnAsHole(cylinder(trial / 2, recessDepth + over), ask).at(0, 0, (over - recessDepth) / 2);
    return union(recess, bore(fastener(thread).normal));
  }
  if (kind === "countersink") {
    const r = trial / 2;
    const { csinkAngle } = fastener(thread);
    // A 90° cone is as wide as it is deep: tan(45°) is not quite 1 in binary.
    const slope = csinkAngle === 90 ? 1 : Math.tan((csinkAngle / 2) * (Math.PI / 180));
    const deep = r / slope + over;
    const sink = drawnAsHole(cone(0, r + over * slope, deep), ask).at(0, 0, over - deep / 2);
    return union(sink, bore(fastener(thread).normal));
  }
  return drawnAsHole(cylinder(trial / 2, length), ask).at(0, 0, over - length / 2);
}

/** A thread by name, `"M8"` (coarse pitch) or `"1/4-20"`, or given outright in mm. */
export type ThreadSize = string | { diameter: number; pitch: number };

/** Options shared by `threadedRod` and `threadedHole`. */
export interface ThreadOptions {
  /** `"right"` (the default, and nearly every screw) or `"left"`. */
  hand?: "right" | "left";
  /**
   * Radial allowance in mm, default 0 (the ISO basic profile). A rod shrinks
   * and a hole grows by it. A printed pair gives it to both: `c` on each sits
   * `c` apart across the flanks and `2c` at crest and root.
   *
   * @remarks
   * 0.2 is a starting point for FDM with a 0.4 mm nozzle, not a measured fit;
   * tune it on the printer. `between_bodies` reads the gap back.
   */
  clearance?: number;
  /** A fine pitch in place of the coarse one a named size carries: `{ pitch: 1 }` on "M8". */
  pitch?: number;
  /**
   * The ends finished with a 45° cone, as a bought screw's is: `true` for
   * both, or `"top"` or `"bottom"` for one. Cut square, an end is a knife edge
   * and the print check fails it.
   */
  chamfer?: boolean | "top" | "bottom";
}

/** Which of a thread's two ends `chamfer` finishes. */
function finishedEnds(chamfer: ThreadOptions["chamfer"], fn: string): { top: boolean; bottom: boolean } {
  if (chamfer === undefined || typeof chamfer === "boolean") return { top: chamfer === true, bottom: chamfer === true };
  if (chamfer === "top" || chamfer === "bottom") return { top: chamfer === "top", bottom: chamfer === "bottom" };
  throw new Error(`${fn} chamfer says which ends, true, "top" or "bottom"; got ${JSON.stringify(chamfer)}. Its size follows the thread: 45°, from just inside the root`);
}

function threadForm(size: ThreadSize, options: ThreadOptions, fn: string) {
  let diameter: number;
  let pitch: number;
  if (typeof size === "string") {
    diameter = threadDiameter(size);
    pitch = options.pitch ?? threadOf(size).pitch;
  } else if (size && typeof size === "object") {
    diameter = size.diameter;
    pitch = options.pitch ?? size.pitch;
  } else {
    throw new Error(`${fn} takes a size such as "M8" or { diameter, pitch }; got ${JSON.stringify(size)}`);
  }
  if (!(diameter > 0) || !(pitch > 0)) {
    throw new Error(`${fn} needs a positive diameter and pitch; got diameter ${diameter}, pitch ${pitch}`);
  }
  const clearance = options.clearance ?? 0;
  if (!(clearance >= 0)) {
    throw new Error(`${fn} clearance is a radial allowance of 0 or more; got ${clearance}`);
  }
  if (options.hand !== undefined && options.hand !== "right" && options.hand !== "left") {
    throw new Error(`${fn} hand is "right" or "left"; got ${JSON.stringify(options.hand)}`);
  }
  return { diameter, pitch, clearance, hand: options.hand ?? "right" };
}

/**
 * An external ISO 68-1 thread along Z, centred on the origin like `cylinder`;
 * union a head or shank onto it. `size` is `"M8"` (coarse), `"1/4-20"` or
 * `{ diameter, pitch }`.
 *
 * - `chamfer` every free end: `"top"` with a head on the bottom, `true` for a
 *   stud. Cut square, the default, an end fails the print check.
 * - Leave the end a head joins square: a chamfer there is a groove.
 * - The tooth crosses +X at z = 0 of the rod's own frame. A rod and a
 *   `threadedHole` of the same size mate only when their frames are a whole
 *   number of pitches apart along Z.
 * - A nut reading **interfering** is out of phase (move it a whole pitch) or
 *   its hole stops short (place the hole's frame on the face it enters).
 *
 * @example
 *     const bolt = threadedRod("M6", 20, { clearance: 0.2, chamfer: "top" })  // frame at z = 0
 *       .union(cylinder(5, 4).at(0, 0, -12));                   // a head on the bottom end
 *     const nut = box(10, 10, 5).at(0, 0, 2.5)                  // z 0 to 5
 *       .cut(threadedHole("M6", 5, { through: true, clearance: 0.2, chamfer: true }).at(0, 0, 5));
 *     return { bolt, nut };                                      // 5 mm = 5 pitches: in phase
 *
 * @remarks
 * The basic profile: 60° flanks, a core at the basic minor diameter (6.647 mm
 * for M8), flats of P/8 at the crest and P/4 at the root. A 1/4"-20 tripod
 * screw is `threadedRod("1/4-20", 9)`. A hole out of phase can also be turned
 * about Z by 360° × offset / pitch. The hole cutter spans z = +0.5 down to −depth (−depth − 0.5 with `through`); moving a
 * nut off the thread fixes neither mistake. `between_bodies` reads a good pair
 * clear by the clearance across the flanks. The kernel measures every thread
 * against its closed-form volume, the cones included, and refuses one more
 * than 2e-5 off. A chamfer leaves a flat P/16 inside the root, as ISO 4753
 * draws a chamfered end, and takes 0.6 of a pitch off the full thread there.
 * Square is the default because the thread cannot tell an end a head joins
 * from a free one, and a groove under a head would be found by breaking it.
 */
export function threadedRod(size: ThreadSize, length: number, options: ThreadOptions = {}): Shape {
  if (!(length > 0)) throw new Error("threadedRod length must be positive");
  const t = threadForm(size, options, "threadedRod");
  const finished = finishedEnds(options.chamfer, "threadedRod");
  return new Shape(() => ({
    op: "thread",
    diameter: t.diameter,
    pitch: t.pitch,
    from: -length / 2,
    to: length / 2,
    ...(t.hand === "left" ? { hand: "left" } : {}),
    ...(t.clearance > 0 ? { shift: -t.clearance } : {}),
    ...(finished.bottom ? { bottom: "chamfer" } : {}),
    ...(finished.top ? { top: "chamfer" } : {}),
  }), []);
}

/**
 * The cutter for an internal screw thread along Z, entering at z = 0 going
 * down like `holeFor`: a nut, a cap, a threaded boss. Cut it, do not union it.
 * Its tooth crosses +X at the entry face, so a `threadedRod` mates a whole
 * number of pitches away along Z. A hole a machinist will tap is
 * `holeFor(size, depth, { tapped: true })`.
 *
 * - `chamfer: true` opens the mouth with a 45° cone, and the far face too with
 *   `through`; `"top"` is the mouth alone. A square mouth is a knife edge, and
 *   fails the print check wherever it is not the face on the bed.
 *
 * @example box(20, 20, 10).cut(threadedHole("M8", 10, { through: true, chamfer: true }).at(0, 0, 5))  // a nut
 *
 * @remarks
 * It cuts a bore at the minor diameter and the thread out to the major, and
 * overshoots the entry face by 0.5 mm (and the far face with `through`). The
 * cone opens to the major diameter plus P/8 at the face: for `"bottom"`, at
 * exactly `depth`, so give a through hole the depth of what it goes through.
 */
export function threadedHole(
  size: ThreadSize,
  depth: number,
  options: ThreadOptions & { through?: boolean } = {},
): Shape {
  if (!(depth > 0)) throw new Error("threadedHole depth must be positive");
  const t = threadForm(size, options, "threadedHole");
  const over = OVERSHOOT_MM;
  const past = options.through ? over : 0;
  const finished = finishedEnds(options.chamfer, "threadedHole");
  if (options.chamfer === "bottom" && !options.through) {
    throw new Error('threadedHole chamfer: "bottom" opens the face a through hole leaves by, and this one is blind; its mouth is "top", or give it through: true');
  }
  const call = Object.keys(options).length ? callOf("threadedHole", size, depth, options) : callOf("threadedHole", size, depth);
  const cutter = new Shape(() => ({
    op: "thread",
    diameter: t.diameter,
    pitch: t.pitch,
    from: -(depth + past),
    to: over,
    ...(t.hand === "left" ? { hand: "left" } : {}),
    ...(t.clearance > 0 ? { shift: t.clearance } : {}),
    ...(finished.bottom && options.through ? { bottom: { countersink: { face: -depth } } } : {}),
    ...(finished.top ? { top: { countersink: { face: 0 } } } : {}),
  }), []);
  return Shape.cutsHole(cutter, { call, overshoot: over });
}
