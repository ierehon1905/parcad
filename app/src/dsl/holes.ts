import { isObject, list, normalize, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { type Brief } from "./brief";
import { byNearness } from "./frames";
import { type ImportFrame } from "./imports";
import { INCH_SIZE, inchScrew, inchSizes, needsAThread } from "./inch";
import { __parcadFrames } from "./modules";
import { cylinder } from "./primitives";
import { describeArgument } from "./selections";
import { Shape } from "./shape";

// ---------------------------------------------------------------------------
// Fasteners. The numbers a machinist knows by heart, and a script otherwise
// writes as an unchecked literal.
// ---------------------------------------------------------------------------

/** How loosely a clearance hole is drilled, per ISO 273, or ASME B18.2.8 for an inch screw. */
export type Fit = "close" | "normal" | "free";

/**
 * ISO metric coarse fasteners by designation, M2 to M20 (`M2_5` is M2.5), in mm:
 * `pitch` (ISO 261 coarse), `tap` drill, `close`/`normal`/`free` clearance
 * (ISO 273), `head` of a socket head cap screw (ISO 4762), `csink` of a 90°
 * countersunk screw's head at its cone's sharp edge, the widest ISO 10642
 * allows. A size not listed is refused, never guessed.
 *
 * Inch screws, #2 to 1/2, are not in here; the helpers know them by name:
 * `clearance("1/4-20")`.
 */
export const METRIC_FASTENERS: Record<
  string,
  { pitch: number; tap: number; close: number; normal: number; free: number; head: number; csink: number }
> = {
  M2: { pitch: 0.4, tap: 1.6, close: 2.2, normal: 2.4, free: 2.6, head: 3.8, csink: 4.7 },
  M2_5: { pitch: 0.45, tap: 2.05, close: 2.7, normal: 2.9, free: 3.1, head: 4.5, csink: 5.88 },
  M3: { pitch: 0.5, tap: 2.5, close: 3.2, normal: 3.4, free: 3.6, head: 5.5, csink: 6.72 },
  M4: { pitch: 0.7, tap: 3.3, close: 4.3, normal: 4.5, free: 4.8, head: 7.0, csink: 8.96 },
  M5: { pitch: 0.8, tap: 4.2, close: 5.3, normal: 5.5, free: 5.8, head: 8.5, csink: 11.2 },
  M6: { pitch: 1, tap: 5.0, close: 6.4, normal: 6.6, free: 7.0, head: 10.0, csink: 13.44 },
  M8: { pitch: 1.25, tap: 6.8, close: 8.4, normal: 9.0, free: 10.0, head: 13.0, csink: 17.92 },
  M10: { pitch: 1.5, tap: 8.5, close: 10.5, normal: 11.0, free: 12.0, head: 16.0, csink: 22.4 },
  M12: { pitch: 1.75, tap: 10.2, close: 13.0, normal: 13.5, free: 14.5, head: 18.0, csink: 26.88 },
  M16: { pitch: 2, tap: 14.0, close: 17.0, normal: 17.5, free: 18.5, head: 24.0, csink: 33.6 },
  M20: { pitch: 2.5, tap: 17.5, close: 21.0, normal: 22.0, free: 24.0, head: 30.0, csink: 40.32 },
};

/** A screw by its size: what the helpers size a hole by, metric or inch. */
interface Fastener {
  /** `"M5"`, `"1/4"`. */
  size: string;
  diameter: number;
  close: number;
  normal: number;
  free: number;
  head: number;
  counterbore: number;
  csink: number;
  /** The included angle its countersunk head has, degrees. */
  csinkAngle: 90 | 82;
  /** What a tap or a modelled thread takes; missing where an inch name leaves the thread out. */
  thread?: { name: string; pitch: number; tap: number };
  /** The standard each of its sizes is from. */
  from: Record<HoleKind, string>;
}

/** A metric or inch screw by its name, `"M5"` or `"1/4-20"`; refuses one neither table has. */
function fastener(thread: string): Fastener {
  if (typeof thread !== "string") throw new Error(`a screw's size is its name in quotes, "M5" or "1/4-20"; got ${describeArgument(thread)}`);
  const key = thread.trim().toUpperCase().replace(".", "_");
  if (Object.prototype.hasOwnProperty.call(METRIC_FASTENERS, key)) {
    const { pitch, tap, ...sizes } = METRIC_FASTENERS[key];
    const size = key.replace("_", ".");
    return {
      ...sizes,
      size,
      // A script may add a size of its own; only an M size's name is its diameter.
      diameter: Number(size.replace("M", "")),
      counterbore: sizes.head + 1,
      csinkAngle: 90,
      thread: { name: size, pitch, tap },
      from: {
        close: "ISO 273 fine",
        normal: "ISO 273 medium",
        free: "ISO 273 coarse",
        tap: "tap drill, d − pitch",
        "self-tap": SELF_TAP_RULE,
        counterbore: DIN_974.includes(size) ? "ISO 4762 head + 1, as DIN 974-1" : "ISO 4762 head + 1",
        countersink: "ISO 10642 head",
      },
    };
  }
  const inch = inchScrew(thread);
  if (inch) {
    return {
      ...inch,
      csinkAngle: 82,
      from: {
        close: "ASME B18.2.8 close",
        normal: "ASME B18.2.8 normal",
        free: "ASME B18.2.8 loose",
        tap: `usual ${inch.thread?.series} tap drill`,
        "self-tap": SELF_TAP_RULE,
        counterbore: "ASME B18.3 counterbore",
        countersink: "ASME B18.3 flat head, 82°",
      },
    };
  }
  throw new Error(
    `no fastener data for ${thread}. Known sizes: ${Object.keys(METRIC_FASTENERS)
      .map((k) => k.replace("_", "."))
      .join(", ")}, and in inches ${inchSizes().join(", ")}. Add it to METRIC_FASTENERS, or write the diameter out and say where it came from`,
  );
}

/** The thread a size names, or the refusal listing the ones it comes in. */
function threadOf(thread: string): { name: string; pitch: number; tap: number } {
  const screw = fastener(thread);
  if (!screw.thread) throw new Error(needsAThread(screw.size));
  return screw.thread;
}

/** The nominal diameter of a size: `"M2.5"` is 2.5, `"1/4-20"` 6.35. */
function threadDiameter(thread: string): number {
  return fastener(thread).diameter;
}

/** A size as a hole's name writes it: `"m2_5"` is `"M2.5"`. An inch size says its thread only for a tap, the one hole the thread changes. */
function sizeName(thread: string, kind?: HoleKind): string {
  return kind === "tap" ? threadOf(thread).name : fastener(thread).size;
}

/** A length to the nearest micron, so 2.6 + 0.1 draws 2.7 and not 2.7000000000000002. */
function nearestMicron(mm: number): number {
  return Math.round(mm * 1e6) / 1e6;
}

/**
 * What a hole helper sizes a hole for: a clearance a screw passes through
 * (`"close"`, `"normal"`, `"free"`), a drill for a tap (`"tap"`), or
 * a pilot a thread-forming screw cuts its own thread in (`"self-tap"`).
 */
export type HoleFit = Fit | "tap" | "self-tap";

/** Every kind of hole the helpers size: a fit, or the recess a screw's head sits in. */
export type HoleKind = HoleFit | "counterbore" | "countersink";

const HOLE_FITS: HoleFit[] = ["close", "normal", "free", "tap", "self-tap"];

const HOLE_KINDS: HoleKind[] = [...HOLE_FITS, "counterbore", "countersink"];

/**
 * A thread-forming screw's pilot as a share of its diameter, for ABS, ABS/PC
 * and PS: "Design recommendations for EJOT PT screws", hole diameter d_b, in
 * Böllhoff's catalogue 8705, "Self-tapping fasteners". No table read covers
 * PLA or PETG.
 */
const SELF_TAP_OF_D = 0.8;

const SELF_TAP_RULE = "EJOT PT for ABS, 0.8 × d";

/**
 * The sizes whose counterbore, the head plus 1 mm, is also DIN 974-1's, as two
 * fastener suppliers' charts reproduce that paid standard (Premsa, Noramark).
 * It gives M2 4.4, M5 10, M8 15 and M10 18 where this gives 4.8, 9.5, 14 and 17.
 */
const DIN_974 = ["M2.5", "M3", "M4", "M6"];

/** The standard's diameter for a kind of hole of a size, and the standard it is from. */
function standardHole(thread: string, kind: HoleKind): { nominal: number; standard: string } {
  const screw = fastener(thread);
  const standard = screw.from[kind];
  switch (kind) {
    case "close":
    case "normal":
    case "free":
    case "counterbore":
      return { nominal: screw[kind], standard };
    case "tap":
      return { nominal: threadOf(thread).tap, standard };
    case "self-tap":
      return { nominal: nearestMicron(SELF_TAP_OF_D * screw.diameter), standard };
    case "countersink":
      return { nominal: screw.csink, standard };
  }
}

/** A tested diameter for one kind of hole on the user's printer, for `brief: { holeFits }`. */
export interface HoleFitEntry {
  /** The diameter to draw, mm: the one that worked on the user's printer. */
  diameter: number;
  /** How it was found, in the user's words: "coupon, PLA, 0.2 mm layers, 2026-12-14". */
  because: string;
}

/** What one part's brief says its printer does to holes. */
interface HoleCalibration {
  /** Added to every hole without a tested diameter: `holesPrintSmallerByMm`, where `drawHolesLarger` asks for it. */
  largerByMm?: number;
  /** By hole name, "M2 self-tap". */
  fits: Record<string, HoleFitEntry>;
}

/** Where a sized hole's diameter came from. */
type HoleFrom = "holeFits" | "holesPrintSmallerByMm" | "uncalibrated" | "written" | "coupon";

/** One hole a helper sized: what it is, the standard's size for it, and what is drawn. */
interface HoleSize {
  /** "M2 self-tap". */
  hole: string;
  nominal: number;
  standard: string;
  drawn: number;
  from: HoleFrom;
  because?: string;
  /** A brief gives this hole a tested diameter of its own for lying on its side. */
  sidewaysFit?: true;
}

/** A hole's name: its size and kind, and "sideways" for one whose axis lies on the bed. */
function holeName(thread: string, kind: HoleKind, sideways = false): string {
  return `${sizeName(thread, kind)} ${kind}${sideways ? " sideways" : ""}`;
}

/** The first brief of `frames` to state this hole, outermost first: one printer prints an assembly, so the importer's word wins over a part's own. */
function testedFit(hole: string, calibrations: HoleCalibration[]): HoleFitEntry | undefined {
  return calibrations.find((c) => Object.prototype.hasOwnProperty.call(c.fits, hole))?.fits[hole];
}

/**
 * A hole sized for the printer the briefs describe: its tested diameter, else
 * the standard's plus the shrink a brief asks to draw, else the standard's. A
 * sideways hole with no tested diameter of its own takes the upright one's.
 */
function sizeHole(thread: string, kind: HoleKind, sideways = false, frames: ImportFrame[] = runState.importing): HoleSize {
  const { nominal, standard } = standardHole(thread, kind);
  const hole = holeName(thread, kind, sideways);
  const calibrations = [runState.briefHoles ?? runState.seededHoles, ...frames.map((frame) => frame.holes ?? frame.seededHoles)].filter((c) => c !== undefined);
  const tested = testedFit(hole, calibrations) ?? testedFit(holeName(thread, kind), calibrations);
  const own = testedFit(holeName(thread, kind, true), calibrations) && { sidewaysFit: true as const };
  if (tested) return { hole, nominal, standard, drawn: tested.diameter, from: "holeFits", because: tested.because, ...own };
  const larger = calibrations.find((c) => c.largerByMm !== undefined)?.largerByMm;
  if (larger !== undefined) return { hole, nominal, standard, drawn: nearestMicron(nominal + larger), from: "holesPrintSmallerByMm", ...own };
  return { hole, nominal, standard, drawn: nominal, from: "uncalibrated", ...own };
}

/** A hole this run sized, once per name, size and source. */
interface HoleAsked extends HoleSize {
  /** A number helper returned it, so what is drawn at it has to be found. */
  asNumber: boolean;
  /** Where it was first asked for, "bodies/key.js:66", when the runner can say. */
  at?: string;
}

/** A cylinder or cone the script drew: every hole a cut can make from a size. */
interface RoundPrimitive {
  radii: number[];
  /** The hole it was drawn as, by index into {@link holesAsked}, when a helper drew it. */
  ask?: number;
  /** Its node in the graph, once built. */
  node?: number;
}

/** One sizing to check against the briefs the run ends with. */
interface Sizing {
  thread: string;
  kind: HoleKind;
  sideways: boolean;
  drawn: number;
  frames: ImportFrame[];
  hole: string;
  at?: string;
}

function forgetHoles(): void {
  runState.holesAsked = [];
  runState.holesAskedAt = new Map();
  runState.sizings = new Map();
  runState.roundPrimitives = [];
  runState.briefHoles = undefined;
}

/** A brief's hole keys, as the helpers read them. */
function holeCalibrationOf(declared: Brief): HoleCalibration {
  const fits: Record<string, HoleFitEntry> = {};
  for (const [key, entry] of Object.entries(declared.holeFits ?? {})) fits[readHoleName(key).name] = entry;
  return { ...(declared.drawHolesLarger && { largerByMm: declared.holesPrintSmallerByMm }), fits };
}

/** Record a sized hole and return its index. */
function askHole(size: HoleSize, how: { asNumber: boolean; check?: { thread: string; kind: HoleKind; sideways: boolean } }): number {
  const key = [size.hole, size.drawn, size.from, size.because ?? ""].join("\0");
  let index = runState.holesAskedAt.get(key);
  if (index === undefined) {
    index = runState.holesAsked.push({ ...size, asNumber: false, ...atLine(new Error().stack) }) - 1;
    runState.holesAskedAt.set(key, index);
  }
  runState.holesAsked[index].asNumber ||= how.asNumber;
  if (how.check) {
    const frames = [...runState.importing];
    const where = `${key}\0${frames.map((frame) => frame.run).join(",")}`;
    if (!runState.sizings.has(where)) runState.sizings.set(where, { ...how.check, drawn: size.drawn, hole: size.hole, at: runState.holesAsked[index].at, frames });
  }
  return index;
}

/**
 * What a number helper returns for a hole: its diameter, and in a tracing run
 * that plus a signature of the hole's own, a millionth of a millimetre or
 * two, which arithmetic on the number carries into the primitive it ends in.
 * The multiples of the golden ratio keep a sum of two from passing for a third.
 */
function holeNumber(ask: number): number {
  return runState.holesAsked[ask].drawn + (runState.tracingHoles ? holeSignature(ask) : 0);
}

function holeSignature(ask: number): number {
  return 1e-6 * (1 + (((ask + 1) * 0.6180339887498949) % 1));
}

/** The innermost line of the script's own project in `stack`, as "file:line". */
function atLine(stack: string | undefined): { at?: string } {
  const frame = __parcadFrames(stack).find((f) => f.part === undefined);
  return frame ? { at: `${frame.file}:${frame.line}` } : {};
}

/** Note a cylinder or cone, in the order the script draws them. */
function roundPrimitive(shape: Shape, ...radii: number[]): Shape {
  return Shape.roundAs(shape, runState.roundPrimitives.push({ radii }) - 1);
}

/** Mark a cutter a helper drew as the hole it is. */
function drawnAsHole(cutter: Shape, ask: number): Shape {
  const index = cutter.roundIndex;
  if (index !== undefined) runState.roundPrimitives[index].ask = ask;
  return cutter;
}

/** How much taller than its hole a helper's cutter is drawn, mm; why is in {@link holeFor}'s remarks. */
const OVERSHOOT_MM = 0.5;

/** A helper's call as a script writes it, for a refusal to name: `holeFor("M6", 12)`. */
function callOf(helper: string, ...args: unknown[]): string {
  const written = (arg: unknown) => (typeof arg === "number" ? String(nearestMicron(arg)) : typeof arg === "string" ? JSON.stringify(arg) : "{...}");
  return `${helper}(${args.map(written).join(", ")})`;
}

/**
 * A brief that says how holes are drawn for this printer, reached after a
 * helper sized a hole without it. A runner that catches it runs the part
 * again with that brief from the start; one that does not reports the message.
 */
class HolesSizedEarly extends Error {
  constructor(
    readonly calibration: HoleCalibration,
    /** The import whose own brief it is; undefined for the part's. */
    readonly frame: ImportFrame | undefined,
    message: string,
  ) {
    super(message);
  }
}

/** Ends a tracing run where it would start to build. */
class HolesTraced extends Error {}

/**
 * Stop at a brief that would size a hole already asked for another way.
 * Stopping here and not at the end of the run is what makes the second run
 * cheap: in a project of several files only its constants have run so far.
 */
function checkHolesSizedBy(calibration: HoleCalibration, frame: ImportFrame | undefined): void {
  for (const sized of runState.sizings.values()) {
    const now = sizeHole(sized.thread, sized.kind, sized.sideways, sized.frames);
    if (now.drawn === sized.drawn) continue;
    const message =
      `the brief says how holes are drawn for this printer, and the ${sized.hole} hole${sized.at ? ` at ${sized.at}` : ""} was sized before the brief was reached: ` +
      `Ø${sized.drawn} where the brief says Ø${now.drawn}`;
    const seeded = frame ? frame.seededHoles : runState.seededHoles;
    if (seeded === undefined) {
      throw new HolesSizedEarly(calibration, frame, `${message}. Call brief() before the first hole helper; in a project of several files, in the first file part.js imports`);
    }
    throw new Error(`${message}. Run again with that brief from its first line it was still sized differently: write the brief's numbers out, none read from a hole's size.`);
  }
}

/**
 * @internal Run a part and build it, and find what its number helpers' holes
 * were drawn by. A brief reached after holes it sizes (in part.js below its
 * imports, say) runs the part again with that brief from its first line.
 *
 * A number cannot say which call returned it, and sizes collide (an M2
 * clearance and an M3 pilot are both 2.4), so `trace` runs the script once
 * more with every helper's number carrying a signature, and reads the
 * signatures off the radii. That run builds nothing and is thrown away.
 * `variant` is the one to build, of those the part's `partParams` declares.
 */
export function __parcadRunPart<T>(attempt: () => T, trace?: () => boolean, variant?: string): T {
  runState.askedVariant = variant;
  runState.seededHoles = undefined;
  runState.tracingHoles = false;
  runState.builtHoles = [];
  try {
    let result: T;
    try {
      result = attempt();
    } catch (e) {
      if (!(e instanceof HolesSizedEarly)) throw e;
      runState.seededHoles = e.calibration;
      result = attempt();
    }
    if (trace) runState.builtHoles = sizedHoles(runState.holesAsked.some((asked) => asked.asNumber) && trace() ? tracedPrimitives(attempt) : undefined);
    return result;
  } finally {
    runState.askedVariant = undefined;
    runState.seededHoles = undefined;
    runState.tracingHoles = false;
  }
}

/** @internal Whether `error` is one `__parcadRunPart` answers by running the part again: a runner lets it through. */
export function __parcadRunsAgain(error: unknown): boolean {
  return error instanceof HolesTraced || (error instanceof HolesSizedEarly && error.frame === undefined && runState.seededHoles === undefined);
}

/** @internal The holes the part `__parcadRunPart` ran sized, with the primitives drawn at each: for the reply, beside the graph and never in it. */
export function __parcadTakeHoles(): SizedHole[] {
  const taken = runState.builtHoles;
  runState.builtHoles = [];
  return taken;
}

/** The radii of a run with signed numbers, primitive by primitive; undefined when it did not draw what the real run drew. */
function tracedPrimitives(attempt: () => unknown): number[][] | undefined {
  const real = {
    notes: runState.notes,
    notesChars: runState.notesChars,
    notesDropped: runState.notesDropped,
    declaredBrief: runState.declaredBrief,
    loadedFiles: runState.loadedFiles,
    filesRunning: runState.filesRunning,
    fileSources: runState.fileSources,
    topLevelDeclared: runState.topLevelDeclared,
    declaredVariants: runState.declaredVariants,
    holesAsked: runState.holesAsked,
    holesAskedAt: runState.holesAskedAt,
    sizings: runState.sizings,
    roundPrimitives: runState.roundPrimitives,
    briefHoles: runState.briefHoles,
    jointGapMm: runState.jointGapMm,
    cutsMarked: runState.cutsMarked,
  };
  runState.tracingHoles = true;
  try {
    attempt();
  } catch {
    // A traced run ends at build; one that failed on its signed numbers is caught below by what it drew.
  }
  const traced = { asked: runState.holesAsked, primitives: runState.roundPrimitives };
  Object.assign(runState, real);
  runState.importing = [];
  runState.importCallStack = undefined;
  runState.tracingHoles = false;
  const same =
    traced.asked.length === runState.holesAsked.length &&
    traced.asked.every((asked, i) => asked.hole === runState.holesAsked[i].hole && asked.drawn === runState.holesAsked[i].drawn) &&
    traced.primitives.length === runState.roundPrimitives.length &&
    traced.primitives.every((p, i) => p.radii.length === runState.roundPrimitives[i].radii.length && p.radii.every((r, k) => Math.abs(r - runState.roundPrimitives[i].radii[k]) < 1e-4));
  return same ? traced.primitives.map((p) => p.radii) : undefined;
}

/**
 * Each sized hole with the primitives drawn at it. With the radii of a traced
 * run a primitive is the hole's whose signature it carries, whatever the
 * script added to the number; without them it is the one of its size, or
 * "M2 normal or M3 self-tap" where several are.
 */
function sizedHoles(traced: number[][] | undefined): SizedHole[] {
  const drawn = new Map<string, { asks: number[]; nodes: number[]; radiusNodes: number[] }>();
  const entry = (asks: number[]) => {
    const key = asks.join(",");
    const known = drawn.get(key);
    if (known) return known;
    const made = { asks, nodes: [], radiusNodes: [] };
    drawn.set(key, made);
    return made;
  };
  runState.holesAsked.forEach((_, ask) => entry([ask]));
  const numbers = runState.holesAsked.map((asked, ask) => ({ asked, ask })).filter(({ asked }) => asked.asNumber);
  runState.roundPrimitives.forEach((primitive, i) => {
    if (primitive.node === undefined) return;
    if (primitive.ask !== undefined) {
      entry([primitive.ask]).nodes.push(primitive.node);
      return;
    }
    const matching = (as: 1 | 2) =>
      numbers.filter(({ asked, ask }) =>
        primitive.radii.some((r, k) =>
          traced ? Math.abs(as * (traced[i][k] - r) - holeSignature(ask)) < 1e-11 : nearestMicron(as * r) === asked.drawn,
        ),
      );
    const asDiameter = matching(2);
    const asRadius = asDiameter.length ? [] : matching(1);
    // A cone can be two holes at once, its recess's and its screw's; a cylinder one.
    const groups = traced || primitive.radii.length > 1 ? asDiameter.map(({ ask }) => [ask]) : asDiameter.length ? [asDiameter.map(({ ask }) => ask)] : [];
    for (const asks of groups) entry(asks).nodes.push(primitive.node);
    for (const { ask } of asRadius) entry([ask]).radiusNodes.push(primitive.node);
  });
  const shared = new Set([...drawn.values()].filter((e) => e.asks.length > 1).flatMap((e) => e.asks));
  return [...drawn.values()]
    .filter((e) => e.asks.length > 1 || e.nodes.length || !shared.has(e.asks[0]))
    .map(({ asks, nodes, radiusNodes }) => {
      const all = asks.map((ask) => runState.holesAsked[ask]);
      const [first] = all;
      return {
        hole: all.map((asked) => asked.hole).join(" or "),
        nominal_mm: first.nominal,
        standard: [...new Set(all.map((asked) => asked.standard))].join(" or "),
        drawn_mm: first.drawn,
        from: first.from,
        ...(first.because !== undefined && { because: first.because }),
        ...(first.sidewaysFit && { sideways_fit: true }),
        ...(nodes.length && { nodes }),
        ...(radiusNodes.length && { radius_nodes: radiusNodes }),
        ...(first.at !== undefined && { at: first.at }),
      };
    });
}

/** @internal A sized hole as a runner hands it to the host: `SizedHole` in `parcad-evaluation`. */
export interface SizedHole {
  hole: string;
  nominal_mm: number;
  standard: string;
  drawn_mm: number;
  from: HoleFrom;
  because?: string;
  /** The brief gives this hole a tested diameter of its own for lying on its side. */
  sideways_fit?: boolean;
  /** The primitives drawn for this hole, by index into the graph's nodes. */
  nodes?: number[];
  /** The primitives whose radius is this hole's diameter: a diameter passed as a radius. */
  radius_nodes?: number[];
  at?: string;
}

/** A hole's name: a metric or inch size, then its kind. */
const NAMED_HOLE = new RegExp(`^\\s*(m\\d+(?:[._]\\d+)?|${INCH_SIZE})\\s+(\\S.*?)\\s*$`, "i");

/** A size and kind of hole as a person writes it, `"M2 self-tap"`, read into its parts; refuses what names no known one. */
function readHoleName(written: string): { name: string; thread: string; kind: HoleKind; sideways: boolean } {
  const match = typeof written === "string" ? NAMED_HOLE.exec(written) : null;
  const kinds = list(HOLE_KINDS.map((k) => `"${k}"`));
  if (!match) {
    throw new Error(
      `a hole is named by its size and kind, "M2 self-tap" or "M3 counterbore", the kind one of ${kinds}, and "sideways" after it for a hole whose axis lies on the bed; got ${describeArgument(written)}`,
    );
  }
  const thread = match[1];
  const { size, thread: { name: threadName } = {} } = fastener(thread);
  const words = match[2].split(/\s+/);
  const last = normalize(words[words.length - 1]);
  const side = words.length > 1 && ["sideways", "horizontal", "vertical"].includes(last) ? last : undefined;
  if (side) words.pop();
  const asked = normalize(words.join(""));
  const kind = HOLE_KINDS.find((k) => normalize(k) === asked);
  if (!kind) {
    const near = byNearness(asked, HOLE_KINDS.map(normalize))[0];
    const meant = HOLE_KINDS.find((k) => normalize(k) === near);
    throw new Error(
      `"${written}" names no kind of hole${meant ? `; did you mean "${threadName ?? size} ${meant}"?` : "."} A hole's kind is one of ${kinds}, with "sideways" after it for a hole whose axis lies on the bed`,
    );
  }
  if (side === "horizontal" || side === "vertical") {
    throw new Error(`"${written}": ${readBothWays(side)}; write "${holeName(thread, kind, true)}" for a hole lying on its side, its axis along the bed, and "${holeName(thread, kind)}" for an upright one`);
  }
  return { name: holeName(thread, kind, side !== undefined), thread, kind, sideways: side !== undefined };
}

/** Why a hole is never called horizontal or vertical here. */
function readBothWays(word: string): string {
  return `"${word}" is read both ways, as the hole's axis and, by Bambu Lab, as its opening`;
}

/** Refuse an option that says which way a hole lies in a word that is read both ways; hint at `sideways` for any other that means it. */
function sidewaysHint(who: string): (key: string) => string | undefined {
  return (key) => {
    const word = normalize(key);
    if (word === "horizontal" || word === "vertical") {
      throw new Error(`${who} has no ${word} option: ${readBothWays(word)}; write sideways: true for a hole lying on its side, its axis along the bed, and leave it out for an upright one`);
    }
    return ["onside", "lying", "onitsside"].includes(word) ? "sideways: true" : undefined;
  };
}

/** A `sideways` option as a helper takes it: true for a hole whose axis lies on the bed as it prints. */
function readSideways(options: unknown, who: string, example: string): boolean {
  if (options === undefined) return false;
  if (!isObject(options)) throw new Error(`${who}'s options are an object, ${example}; got ${describeArgument(options)}`);
  const named = unknownKeys(options, ["sideways"], sidewaysHint(who));
  if (named) throw new Error(`${who}'s options ${named}; it takes sideways, ${example}`);
  if (options.sideways !== undefined && typeof options.sideways !== "boolean") {
    throw new Error(`${who}'s sideways is true or false: true for a hole whose axis lies on the bed as it prints; got ${describeArgument(options.sideways)}`);
  }
  return options.sideways === true;
}

/** A kind of hole as a helper takes it, or the refusal naming the ones there are. */
function readFit<K extends HoleKind>(fit: unknown, who: string, fits: readonly K[]): K {
  const known = fits.find((f) => typeof fit === "string" && normalize(f) === normalize(fit));
  if (known) return known;
  const other = HOLE_KINDS.find((f) => typeof fit === "string" && normalize(f) === normalize(fit));
  if (other === "self-tap") throw new Error(`${who} sizes a hole a screw passes through; a self-tapping screw's pilot is holeDiameter("M3", "self-tap")`);
  if (other === "tap") throw new Error(`${who} sizes a hole a screw passes through; a drill for a tap is tapDrill("M3")`);
  if (other) throw new Error(`${who} cuts a screw's hole; the head's ${other} is ${other === "counterbore" ? 'counterbore("M3")' : 'countersink("M3")'}, its diameter holeDiameter("M3", "${other}")`);
  throw new Error(`${who}'s fit is one of ${list(fits.map((f) => `"${f}"`))}; got ${describeArgument(fit)}`);
}

/**
 * The diameter for a hole of a named size and kind, sized for the user's
 * printer when the part's `brief` says how it makes holes.
 *
 * - `thread`: `"M5"`, `"1/4-20"`, or `"#8"` where no thread is cut.
 * - `kind`: `"close"`, `"normal"` (the default) or `"free"` clearance, `"tap"`
 *   (a drill for a tap), `"self-tap"` (a thread-forming screw's pilot), or the
 *   head's `"counterbore"` or `"countersink"`.
 * - `brief: { holeFits: { "M2 self-tap": { diameter, because } } }` draws
 *   that tested diameter; `drawHolesLarger: true` adds
 *   `holesPrintSmallerByMm` to the rest. The reply's `holes` measures each.
 * - It is a diameter in mm: `cylinder(holeDiameter("M2", "self-tap") / 2, 6)`.
 *
 * @example
 *     const pilot = holeDiameter("M2", "self-tap");   // 1.6 + 0.1
 *     const plate = box(20, 20, 6).cut(cylinder(pilot / 2, 8).at(0, 0, 4));
 *     return { bodies: { plate }, brief: { holesPrintSmallerByMm: 0.1, drawHolesLarger: true } };
 *
 * @remarks
 * Clearances are ISO 273 and, for an inch screw, ASME B18.2.8; a self-tapping
 * pilot is EJOT's 0.8 × d.
 */
export function holeDiameter(thread: string, kind: HoleKind = "normal", options?: { sideways?: boolean }): number {
  const asked = readFit(kind, "holeDiameter()", HOLE_KINDS);
  const sideways = readSideways(options, "holeDiameter()", `holeDiameter("M2", "self-tap", { sideways: true })`);
  const size = sizeHole(thread, asked, sideways);
  return holeNumber(askHole(size, { asNumber: true, check: { thread, kind: asked, sideways } }));
}

/** Drill diameter for a coarse-pitch tapped hole, sized for the printer as {@link holeDiameter} is: `tapDrill("M6")` is 5.0 uncalibrated. */
export function tapDrill(thread: string): number {
  return holeDiameter(thread, "tap");
}

/** Clearance hole diameter, ISO 273 or ASME B18.2.8, sized for the printer as {@link holeDiameter} is: `clearance("M6")` is 6.6 uncalibrated, close fit 6.4. */
export function clearance(thread: string, fit: Fit = "normal"): number {
  return holeDiameter(thread, readFit(fit, "clearance()", ["close", "normal", "free"]));
}

/**
 * Counterbore for a socket head cap screw: the diameter to bore and how deep.
 *
 * The bore is the head diameter plus 1 mm of drill clearance, or ASME B18.3's
 * own for an inch screw, sized for the printer as {@link holeDiameter} is; the
 * depth is the head height, which for these screws is the thread diameter
 * itself, and is never calibrated.
 */
export function counterbore(thread: string, options?: { sideways?: boolean }): { diameter: number; depth: number } {
  const sideways = readSideways(options, "counterbore()", `counterbore("M3", { sideways: true })`);
  const size = sizeHole(thread, "counterbore", sideways);
  const ask = askHole(size, { asNumber: true, check: { thread, kind: "counterbore", sideways } });
  return { diameter: holeNumber(ask), depth: threadDiameter(thread) };
}

/** What {@link holeFor} takes besides the size and depth. */
export interface HoleOptions {
  /** What the hole is for, `"normal"` without it: see {@link HoleFit}. */
  fit?: HoleFit;
  /** The same as `fit: "tap"`. */
  tapped?: boolean;
  /** Also clears the far face. */
  through?: boolean;
  /** A hole whose axis lies on the bed as its body prints: sized by the brief's sideways entry when it has one. */
  sideways?: boolean;
  /** A diameter written out for this one hole, mm, with `because`; the brief's calibration does not touch it. */
  diameter?: number;
  /** Where a written `diameter` came from. */
  because?: string;
}

const HOLE_OPTION_KEYS = ["fit", "tapped", "through", "sideways", "diameter", "because"];

/**
 * A hole cutter along Z for a named fastener, entering at z = 0 going down:
 * place it at the face it enters. Sized for the user's printer by
 * `brief: { holeFits }`, as {@link holeDiameter} says.
 *
 * - `thread` is metric, `"M5"`, or inch, `"1/4-20"` or `"#8"`; never a number.
 * - `fit` says what the hole is for: `"close"`, `"normal"` (the default),
 *   `"free"`, `"tap"` or `"self-tap"`; `through` also clears the far face.
 * - It overshoots the entry face by 0.5 mm. A modelled thread is `threadedHole`.
 * - A one-off size is `{ diameter, because }`, the reason in words.
 *
 * @example box(60, 30, 6).cut(holeFor("M5", 6, { through: true }).at(20, 0, 3))  // entering the top face
 *
 * @remarks
 * The cutter overshoots the entry face by 0.5 mm, and the far face with
 * `through`: a tool ending exactly on a face leaves a zero-thickness sliver,
 * and one starting on it can cost the rim a selector was going to reach.
 */
export function holeFor(thread: string, depth: number, options: HoleOptions = {}): Shape {
  if (!(depth > 0)) throw new Error("hole depth must be positive");
  if (!isObject(options)) throw new Error(`holeFor's options are an object, { fit: "self-tap", through: true }; got ${describeArgument(options)}`);
  const named = unknownKeys(options, HOLE_OPTION_KEYS, (key, value) =>
    ["kind", "type", "for", "class"].includes(normalize(key)) ? spelled("fit", value) : sidewaysHint("holeFor")(key),
  );
  if (named) throw new Error(`holeFor's options ${named}; it takes ${list(HOLE_OPTION_KEYS)}`);
  const fit = readFit(options.fit ?? "normal", "holeFor", HOLE_FITS);
  if (options.tapped && fit === "self-tap") {
    throw new Error(`holeFor was given tapped: true and fit: "self-tap"; a drill for a tap is fit: "tap", and a self-tapping screw needs no tap, so give one of them`);
  }
  const kind = options.tapped ? "tap" : fit;
  if (options.sideways !== undefined && typeof options.sideways !== "boolean") {
    throw new Error(`holeFor's sideways is true or false: true for a hole whose axis lies on the bed as it prints; got ${describeArgument(options.sideways)}`);
  }
  const sideways = options.sideways === true;
  let ask: number;
  let diameter: number;
  if (options.diameter !== undefined) {
    if (!(typeof options.diameter === "number" && options.diameter > 0 && Number.isFinite(options.diameter))) {
      throw new Error(`holeFor's diameter is a diameter in mm, above zero; got ${describeArgument(options.diameter)}`);
    }
    if (!(typeof options.because === "string" && options.because.trim())) {
      throw new Error(
        `holeFor was given diameter: ${options.diameter} and no because; a size written out says where it came from, ` +
          `{ diameter: ${options.diameter}, because: "coupon, 2026-12-14" }, or the brief states it once for every such hole: brief: { holeFits: { "${holeName(thread, kind)}": { diameter: ${options.diameter}, because } } }`,
      );
    }
    const { nominal, standard } = standardHole(thread, kind);
    diameter = options.diameter;
    ask = askHole({ hole: holeName(thread, kind, sideways), nominal, standard, drawn: diameter, from: "written", because: options.because }, { asNumber: false });
  } else {
    if (options.because !== undefined) throw new Error(`holeFor was given because and no diameter; because says where a written diameter came from, { diameter: 1.75, because: "coupon" }`);
    const size = sizeHole(thread, kind, sideways);
    diameter = size.drawn;
    ask = askHole(size, { asNumber: false, check: { thread, kind, sideways } });
  }
  const over = OVERSHOOT_MM;
  const past = options.through ? over : 0;
  const length = depth + over + past;
  const cutter = drawnAsHole(cylinder(diameter / 2, length), ask);
  const call = Object.keys(options).length ? callOf("holeFor", thread, depth, options) : callOf("holeFor", thread, depth);
  return Shape.cutsHole(cutter, { call, overshoot: over }).at(0, 0, over - length / 2);
}

export { type HoleAsked, type HoleCalibration, HolesSizedEarly, HolesTraced, OVERSHOOT_MM, type RoundPrimitive, type Sizing, askHole, callOf, checkHolesSizedBy, drawnAsHole, fastener, forgetHoles, holeCalibrationOf, holeName, nearestMicron, readHoleName, roundPrimitive, sidewaysHint, sizeHole, sizeName, standardHole, threadDiameter, threadOf };
