import { isObject, list, normalize, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { checkHolesSizedBy, fastener, forgetHoles, holeCalibrationOf, nearestMicron, readHoleName, sizeName, standardHole, threadDiameter, type HoleFitEntry, type HoleKind } from "./holes";
import { messageOf } from "./imports";
import { describeArgument } from "./selections";

/**
 * @internal Which of parcad's names a script declared as its own, proved by
 * compiling it: every export is a parameter of every script, so a script that
 * only fails to parse with a name among its parameters is one that declares
 * that name. Nothing is read off the text. Empty when the script parses, or
 * fails for a reason of its own.
 */
/**
 * @internal The older way to state a {@link Brief}: a call at the top of the
 * script. Saved parts carry it, so it stays; a part states its brief once.
 */
export function brief(declared: Brief): void {
  if (runState.importing.length === 0) runState.briefCalled = true;
  declareBrief(declared);
}

const BRIEF_FORM = "return { bodies: { part }, brief: { envelope: [95, 70, 16] } }";

/**
 * @internal State the brief a returned object carries beside its bodies, and take it off
 * the object: an importer spreads the bodies of a part, never what it was for.
 */
export function takeReturnedBrief(returned: unknown): void {
  if (!isObject(returned) || !("brief" in returned)) return;
  if (runState.importing.length === 0 && runState.briefCalled) {
    throw new Error(`the brief is stated twice, by a brief() call and beside the bodies; keep the one beside them, an object: ${BRIEF_FORM}`);
  }
  if (returned.brief === undefined) return;
  declareBrief(returned.brief as Brief);
  if (runState.importing.length > 0) Reflect.deleteProperty(returned, "brief");
}

function declareBrief(declared: Brief): void {
  if (!isObject(declared)) {
    throw new Error(`brief is an object beside the bodies, ${BRIEF_FORM}; got ${describeArgument(declared)}`);
  }
  const named = unknownKeys(declared, BRIEF_KEYS, (key, value) => {
    const normal = key.replace(/[_\- ]/g, "").toLowerCase();
    const own = BRIEF_KEYS.find((known) => known.toLowerCase() === normal);
    if (own !== undefined) return spelled(own, value);
    const synonym = BRIEF_SYNONYMS[normal];
    // An angle under another name may be in another convention, so its number is not carried over.
    if (synonym === "overhangFromBedDeg") return "overhangFromBedDeg, measured from the bed,";
    return synonym === undefined ? undefined : spelled(synonym, value);
  });
  if (named) throw new Error(`brief ${named}. A brief's keys are ${list(BRIEF_KEYS)}.`);
  const envelope = declared.envelope;
  if (envelope !== undefined) {
    if (!Array.isArray(envelope) || envelope.length !== 3 || !envelope.every((d) => typeof d === "number" && d > 0 && Number.isFinite(d))) {
      throw new Error(`brief.envelope is [x, y, z] in mm, each above zero; got ${describeArgument(envelope)}`);
    }
  }
  if (declared.budgetCm3 !== undefined && !(typeof declared.budgetCm3 === "number" && declared.budgetCm3 > 0 && Number.isFinite(declared.budgetCm3))) {
    throw new Error(`brief.budgetCm3 is a volume in cm³, above zero; got ${describeArgument(declared.budgetCm3)}`);
  }
  if (declared.holds !== undefined && !(Array.isArray(declared.holds) && declared.holds.every((h) => typeof h === "string"))) {
    throw new Error(`brief.holds is a list of strings, what the part holds in your own words; got ${describeArgument(declared.holds)}`);
  }
  const angle = declared.overhangFromBedDeg;
  if (angle !== undefined && !(typeof angle === "number" && angle > 0 && angle < 90)) {
    throw new Error(`brief.overhangFromBedDeg is ${OVERHANG_FROM_RULE}; got ${describeArgument(angle)}`);
  }
  if (declared.supports !== undefined && typeof declared.supports !== "boolean") {
    throw new Error(`brief.supports is true when the user prints with supports, their word; got ${describeArgument(declared.supports)}`);
  }
  if (declared.asymmetric !== undefined && !(typeof declared.asymmetric === "string" && declared.asymmetric.trim() !== "")) {
    throw new Error(`brief.asymmetric is the user's reason an unmirrored pair is meant, in words; got ${describeArgument(declared.asymmetric)}`);
  }
  if (declared.gesture !== undefined && typeof declared.gesture !== "string") {
    throw new Error(`brief.gesture is a string; got ${describeArgument(declared.gesture)}`);
  }
  checkPrinter(declared.printer);
  const jointGap = declared.jointGapMm;
  if (jointGap !== undefined && !(typeof jointGap === "number" && jointGap >= 0 && jointGap <= MOST_JOINT_GAP_MM)) {
    throw new Error(`brief.jointGapMm is the room the user's test print showed two pieces need between them, in mm, 0 to ${MOST_JOINT_GAP_MM}; got ${describeArgument(jointGap)}`);
  }
  checkMaterial(declared.material);
  const holes = declared.holesPrintSmallerByMm;
  if (holes !== undefined && !(typeof holes === "number" && holes > -1 && holes < 2)) {
    throw new Error(`brief.holesPrintSmallerByMm is ${HOLES_RULE}; got ${describeArgument(holes)}`);
  }
  if (declared.fitsTestPrinted !== undefined && typeof declared.fitsTestPrinted !== "boolean") {
    throw new Error(`brief.fitsTestPrinted is true or false, the user's word; got ${describeArgument(declared.fitsTestPrinted)}`);
  }
  checkHoleFits(declared.holeFits);
  if (declared.drawHolesLarger !== undefined && typeof declared.drawHolesLarger !== "boolean") {
    throw new Error(`brief.drawHolesLarger is true or false: true draws the hole helpers' holes larger by holesPrintSmallerByMm; got ${describeArgument(declared.drawHolesLarger)}`);
  }
  if (declared.drawHolesLarger && holes === undefined) {
    throw new Error("brief.drawHolesLarger: true draws the hole helpers' holes larger by holesPrintSmallerByMm, which this brief does not state; state it, the user's number, or leave drawHolesLarger out");
  }
  if (Object.keys(declared).length === 0) {
    throw new Error(
      `brief says nothing to judge the part against; its keys are ${list(BRIEF_KEYS)}, and envelope is the one that catches "that's too big"`,
    );
  }
  // What the hole helpers and the joints read is spent in the script: the graph
  // carries the sizes it came to, and stays one any host reads.
  const { holeFits: _fits, drawHolesLarger: _larger, jointGapMm: _gap, ...judged } = declared;
  runState.declaredBrief = Object.keys(judged).length ? judged : undefined;
  const calibration = holeCalibrationOf(declared);
  const frame = runState.importing[runState.importing.length - 1];
  (frame ?? runState).jointGapMm = jointGap;
  if (frame) frame.holes = calibration;
  else runState.briefHoles = calibration;
  checkHolesSizedBy(calibration, frame);
}

/**
 * The most a desktop printer was measured to take off a hole's diameter, mm
 * (Popescu et al., Appl. Sci. 13(1):41, 2023, 0.47 at worst). A pilot is drawn
 * wider than it prints: Bambu Lab draws 2.10 for an M2 screw in PLA.
 */
const MOST_SHRINK_MM = 0.5;

/** The narrowest pilot in that table (Böllhoff 8705, EJOT PT), as a share of d: PE-LD and PP. */
const SELF_TAP_LEAST_OF_D = 0.7;

/** Refuses a `holeFits` that names no known hole, or a diameter that hole could not work at. */
function checkHoleFits(fits: unknown): void {
  if (fits === undefined) return;
  const example = `holeFits: { "M2 self-tap": { diameter: 1.75, because: "coupon, PLA, 2026-12-14" } }`;
  if (!isObject(fits) || Object.keys(fits).length === 0) {
    throw new Error(`brief.${example}: the diameter that worked on the user's printer for each kind of hole, by its name; got ${describeArgument(fits)}`);
  }
  const seen = new Map<string, string>();
  for (const [key, entry] of Object.entries(fits)) {
    let hole: ReturnType<typeof readHoleName>;
    try {
      hole = readHoleName(key);
    } catch (e) {
      throw new Error(`brief.holeFits: ${messageOf(e)}`);
    }
    const twice = seen.get(hole.name);
    if (twice !== undefined) throw new Error(`brief.holeFits names the ${hole.name} hole twice, as "${twice}" and "${key}"; keep one`);
    seen.set(hole.name, key);
    if (typeof entry === "number") {
      throw new Error(
        `brief.holeFits["${key}"] is ${entry}, a number alone; give how it was found too, "${key}": { diameter: ${entry}, because: "coupon, 2026-12-14" }`,
      );
    }
    if (!isObject(entry)) throw new Error(`brief.holeFits["${key}"] is { diameter, because }; got ${describeArgument(entry)}`);
    const named = unknownKeys(entry, ["diameter", "because"], (k, value) =>
      ["d", "dia", "size", "mm", "drawn"].includes(normalize(k)) ? spelled("diameter", value) : ["source", "why", "from", "note"].includes(normalize(k)) ? spelled("because", value) : undefined,
    );
    if (named) throw new Error(`brief.holeFits["${key}"] ${named}; it is { diameter, because }`);
    const d = entry.diameter;
    if (!(typeof d === "number" && d > 0 && Number.isFinite(d))) {
      throw new Error(`brief.holeFits["${key}"].diameter is the diameter to draw in mm, above zero; got ${describeArgument(d)}`);
    }
    if (!(typeof entry.because === "string" && entry.because.trim())) {
      throw new Error(`brief.holeFits["${key}"] needs because: how the user found ${d} works, "coupon, PLA, 2026-12-14"`);
    }
    const why = holeFitCannotWork(hole.thread, hole.kind, d);
    if (why) throw new Error(`brief.holeFits["${key}"] is Ø${d}: ${why}`);
  }
}

/** Why a drawn diameter cannot work for a kind of hole, or undefined when it can. */
function holeFitCannotWork(thread: string, kind: HoleKind, d: number): string | undefined {
  const size = sizeName(thread);
  const screw = threadDiameter(thread);
  const entry = fastener(thread);
  switch (kind) {
    case "close":
    case "normal":
    case "free":
      return d <= screw ? `an ${size} screw is Ø${screw}, so it would not pass; a clearance is wider than the screw, ${standardHole(thread, kind).nominal} by ISO 273` : undefined;
    case "tap":
    case "self-tap": {
      const least = nearestMicron(SELF_TAP_LEAST_OF_D * screw);
      const widest = nearestMicron(screw + MOST_SHRINK_MM);
      if (d > widest) return `over ${widest}, the Ø${screw} screw plus the most any printer was measured to take off a hole, so its thread would not bite; a pilot is narrower, ${standardHole(thread, kind).nominal} by ${standardHole(thread, kind).standard}`;
      if (d < least) return `under ${least}, 0.7 × d, the narrowest pilot EJOT's table gives any plastic (PE-LD and PP); the screw may split the plastic`;
      return undefined;
    }
    case "counterbore":
      return d <= entry.head ? `an ${size} socket head is Ø${entry.head} (ISO 4762), so it would not go in` : undefined;
    case "countersink":
      return d <= screw ? `an ${size} screw is Ø${screw}, so the countersink would be narrower than its shank` : undefined;
  }
}

/** What a `printer` takes; `PRINTER_RULE` in `parcad-core`'s printers.rs says the same. */
const PRINTER_RULE =
  'its name, "Bambu P1S", or its own size, { name: "Voron 2.4", bed: [300, 300, 280] }, bed the largest [x, y, z] it prints in mm';

/** Past this two pieces rattle, and a number is likelier the hole's than the joint's. */
const MOST_JOINT_GAP_MM = 1;

function checkPrinter(printer: unknown): void {
  if (printer === undefined || (typeof printer === "string" && printer.trim())) return;
  if (!isObject(printer)) throw new Error(`brief.printer is ${PRINTER_RULE}; got ${describeArgument(printer)}`);
  const named = unknownKeys(printer, ["name", "bed"], (key, value) => (["size", "volume", "buildvolume", "area"].includes(normalize(key)) ? spelled("bed", value) : undefined));
  if (named) throw new Error(`brief.printer ${named}. It is ${PRINTER_RULE}.`);
  if (printer.name !== undefined && !(typeof printer.name === "string" && printer.name.trim())) {
    throw new Error(`brief.printer's name is a string; got ${describeArgument(printer.name)}`);
  }
  const bed = printer.bed;
  if (!Array.isArray(bed) || bed.length !== 3 || !bed.every((side) => typeof side === "number" && side > 0 && Number.isFinite(side))) {
    throw new Error(`brief.printer is ${PRINTER_RULE}, each side above zero; got bed ${describeArgument(bed)}`);
  }
}

function checkMaterial(material: unknown): void {
  if (material === undefined || typeof material === "string") return;
  if (!isObject(material)) throw new Error(`brief.material is ${MATERIAL_RULE}; got ${describeArgument(material)}`);
  const named = unknownKeys(material, ["name", "strainAtYieldPct", "strainAtBreakPct", "source"], () => undefined);
  if (named) throw new Error(`brief.material ${named}. It is ${MATERIAL_RULE}.`);
  if (typeof material.name !== "string" || !material.name.trim() || typeof material.source !== "string" || !material.source.trim()) {
    throw new Error(`brief.material needs its name and the source of its number: ${MATERIAL_RULE}`);
  }
  const strains = [material.strainAtYieldPct, material.strainAtBreakPct].filter((v) => v !== undefined);
  if (strains.length !== 1) throw new Error(`brief.material states one strain, at yield or at break: ${MATERIAL_RULE}`);
  const pct = strains[0];
  if (!(typeof pct === "number" && pct > 0 && pct < 2000)) {
    throw new Error(`brief.material's strain is a percent above 0, as its datasheet prints it; got ${describeArgument(pct)}`);
  }
}

/**
 * A sheet a body is cut from — plywood, MDF, acrylic — for `.made()`, so the
 * print check holds that body to a saw instead of to a printer.
 *
 * - `thickness` is in mm; `material` is prose the reply echoes.
 * - Give each piece of the sheet its own body: one body is one piece.
 * - A sheet body gets no bed fit, overhang or thin-wall flags. It still
 *   fails for a wall under 0.3 mm or an edge sharper than a saw's 45° bevel,
 *   is flagged when it is in several pieces, and stays in `between_bodies`.
 *
 * @example
 *     const ply = sheet(18, { material: "birch plywood" });
 *     const side = box(18, 300, 400).at(-141, 0, 200).made(ply);
 *     const top = box(300, 300, 18).at(0, 0, 409).made(ply);
 *     return { side, top };
 *
 * @remarks
 * The plant shelves of 2026-11 were 18 mm plywood judged as FDM prints: a
 * 256 mm bed, overhangs, and every 45° rip and 40° mitre read as a feather,
 * so a cleat was blunted by 2 mm to quiet the check. docs/SHEET_GOODS.md is
 * the whole design; this is its first step, which only stops the wrong
 * judgement. Nothing here measures the thickness yet.
 */
export function sheet(thickness: number, options: SheetOptions = {}): Process {
  if (!(typeof thickness === "number" && thickness > 0 && Number.isFinite(thickness))) {
    throw new Error(`sheet() takes the sheet's thickness in mm, above zero: sheet(18); got ${describeArgument(thickness)}`);
  }
  if (!isObject(options)) {
    throw new Error(`sheet() takes its options as an object, { material: "birch plywood" }; got ${describeArgument(options)}`);
  }
  const named = unknownKeys(options, SHEET_KEYS, () => undefined);
  if (named) throw new Error(`sheet() ${named}. Its options are ${list(SHEET_KEYS)}.`);
  if (options.material !== undefined && typeof options.material !== "string") {
    throw new Error(`sheet() material is a string, the stock in your own words; got ${describeArgument(options.material)}`);
  }
  return { kind: "sheet", thickness, ...(options.material !== undefined && { material: options.material }) };
}

/** What {@link sheet} takes besides the thickness. */
export interface SheetOptions {
  /** The stock, in your own words: "poplar plywood B/BB". Echoed, never judged. */
  material?: string;
}

/** How a body is made when it is not printed; {@link sheet} makes one. */
export interface Process {
  kind: "sheet";
  /** mm. */
  thickness: number;
  material?: string;
}

const SHEET_KEYS = ["material"];

/**
 * What the part is for, written as `brief: {...}` beside the bodies. Every
 * build is judged against it, and it never refuses a save.
 *
 * - All of it is the user's word, never written to clear a flag.
 * - Every key is optional; `envelope` catches a part that is too big.
 *
 * @example
 *     const tray = box(90, 60, 12).cut(box(80, 50, 10).at(0, 0, 2));
 *     return { bodies: { tray }, brief: { envelope: [95, 70, 16], budgetCm3: 12, holds: ["3 × 2€"] } };
 *
 * @remarks
 * Every reply carries a `brief` key — with none stated it says the part's
 * size and volume are measured against nothing, which is the whole nudge;
 * a script with a `size` check is told that check holds the size instead.
 * It sits beside `checks` and `mechanism`: what is said of the whole part is a
 * key of what the part returns.
 *
 * The coin-holder session (docs/COIN_HOLDER_REVIEW.md, Appendix C §1) built
 * five designs against "pocket", a word in the first user turn that no reply
 * ever compared anything to: the first build was 97 × 56 × 20 mm and every
 * number in its report was green. Two of that session's six user turns were
 * corrections of a requirement the part did not carry. parcad already held a
 * part's units so a file could not be misread and held nothing about what
 * the part was for.
 */
export interface Brief {
  /** The box the part must fit inside, mm, in any of the six axis orientations. */
  envelope?: [number, number, number];
  /** The plastic it may use, cm³. */
  budgetCm3?: number;
  /** What it holds, in your own words. Prose: the measurement is a `Check`. */
  holds?: string[];
  /** How it is handled — "one hand, thumb only". Prose. */
  gesture?: string;
  /**
   * The machine it is for: a common one by name, "Bambu P1S", or any other by
   * the largest `[x, y, z]` it prints. Each piece is held to that bed.
   */
  printer?: string | { name?: string; bed: [number, number, number] };
  /**
   * Room two printed pieces need between them to go together on the user's
   * printer, mm, from a test print. Every joint that is given no `gap` of its
   * own is cut with it; 0.2 without it.
   */
  jointGapMm?: number;
  /**
   * The filament it is for: a name, or the name with one strain its
   * datasheet states and that datasheet's URL as `source`.
   */
  material?: string | { name: string; strainAtYieldPct?: number; strainAtBreakPct?: number; source: string };
  /**
   * How much smaller than drawn the user's printer makes a hole, on the
   * diameter, mm; negative when larger. Their word, from a coupon or slicer.
   * Press fits are judged with it; it draws nothing larger by itself.
   */
  holesPrintSmallerByMm?: number;
  /**
   * Draw the hole helpers' holes larger by `holesPrintSmallerByMm`, except
   * the ones `holeFits` gives a tested diameter. Leave it out of a part that
   * already adds the number by hand.
   */
  drawHolesLarger?: boolean;
  /** The user's word that a test print has settled the press fits. */
  fitsTestPrinted?: boolean;
  /**
   * The diameter that worked on the user's printer for a kind of hole, by its
   * name ("M2 self-tap", "M3 counterbore"), with how it was found. Every hole
   * helper sizing that hole draws it as it is, with nothing added.
   */
  holeFits?: Record<string, HoleFitEntry>;
  /**
   * The angle from the bed the user's printer prints without support,
   * degrees: 0 a flat ceiling, 90 a vertical wall; a face under it is
   * overhang. The user's word about their printer; without it, 45.
   */
  overhangFromBedDeg?: number;
  /**
   * `true` is the user's word that they print with supports: an overhang is
   * then told with the plastic it takes instead of flagged. Leave it out
   * otherwise, and never write it to clear a flag.
   */
  supports?: boolean;
  /**
   * Why a pair of alike holes stands unmirrored, in the user's words. With
   * it the `symmetry` verdict is stated instead of flagged.
   */
  asymmetric?: string;
}

const BRIEF_KEYS = [
  "envelope",
  "budgetCm3",
  "holds",
  "gesture",
  "printer",
  "jointGapMm",
  "material",
  "overhangFromBedDeg",
  "supports",
  "asymmetric",
  "holesPrintSmallerByMm",
  "drawHolesLarger",
  "holeFits",
  "fitsTestPrinted",
];

/** What a stated `material` takes; `MATERIAL_RULE` in `parcad-core`'s brief.rs says the same. */
const MATERIAL_RULE =
  "{ name, strainAtYieldPct or strainAtBreakPct, source }, the strain in percent from the filament's datasheet and its URL, or a name alone";

/** What `holesPrintSmallerByMm` takes; `HOLES_RULE` in `parcad-core`'s brief.rs says the same. */
const HOLES_RULE =
  "how much smaller than drawn the user's printer makes a hole, on the diameter, in mm, from a test coupon or their slicer's hole compensation: under 2, negative when holes print larger";

/** What `overhangFromBedDeg` takes; `OVERHANG_FROM_RULE` in `parcad-core`'s brief.rs says the same. */
const OVERHANG_FROM_RULE =
  "the angle from the bed the user's printer prints without support, above 0 and under 90: 0 is a flat ceiling, 90 a vertical wall, Bambu Studio's default is 30; a slicer that measures from the vertical, as Cura's support overhang angle does, means 90 less its number";

const BRIEF_SYNONYMS: Record<string, string> = {
  budget: "budgetCm3",
  budgetcm: "budgetCm3",
  budgetmm3: "budgetCm3",
  volume: "budgetCm3",
  maxvolume: "budgetCm3",
  plastic: "budgetCm3",
  size: "envelope",
  maxsize: "envelope",
  fitsin: "envelope",
  bounds: "envelope",
  pocket: "envelope",
  holding: "holds",
  for: "holds",
  filament: "material",
  overhang: "overhangFromBedDeg",
  overhangdeg: "overhangFromBedDeg",
  overhangangle: "overhangFromBedDeg",
  overhangthreshold: "overhangFromBedDeg",
  maxoverhang: "overhangFromBedDeg",
  supportangle: "overhangFromBedDeg",
  supportthreshold: "overhangFromBedDeg",
  thresholdangle: "overhangFromBedDeg",
  support: "supports",
  supportsok: "supports",
  supportsfine: "supports",
  asymmetry: "asymmetric",
  asymmetrical: "asymmetric",
  unmirrored: "asymmetric",
  notmirrored: "asymmetric",
  bed: "printer",
  bedsize: "printer",
  buildvolume: "printer",
  jointgap: "jointGapMm",
  seamgap: "jointGapMm",
  gap: "jointGapMm",
  clearance: "jointGapMm",
  holeshrink: "holesPrintSmallerByMm",
  holeundersize: "holesPrintSmallerByMm",
  holesundersize: "holesPrintSmallerByMm",
  drawlarger: "drawHolesLarger",
  compensateholes: "drawHolesLarger",
  holefit: "holeFits",
  holesizes: "holeFits",
  testedholes: "holeFits",
  holecalibration: "holeFits",
  fitstested: "fitsTestPrinted",
  testprinted: "fitsTestPrinted",
};

/** Notes cap: past these the rest are counted, not kept. */
const NOTES_MAX = 40;

const NOTES_MAX_CHARS = 2000;

/**
 * Report a value the script computed. It appears in the reply's `notes`,
 * marked "from the script, not measured", and changes nothing about the
 * part.
 *
 * - `value` is a number, a string or a list of numbers; `label` names it.
 * - A note is what the script asked for or worked out, never what was
 *   built: quote a measurement for anything that can be measured.
 * - At most 40 notes and 2000 characters; the rest are counted as
 *   `dropped`.
 *
 * @example
 *     const mouth = 23.25 + 0.5;
 *     note("mouth 2€", mouth);
 *     return box(mouth + 4, 30, 10).cut(box(mouth, 30, 8).at(0, 0, 1));
 *
 * @remarks
 * The coin-holder session (docs/COIN_HOLDER_REVIEW.md, §2.6) encoded a
 * string's character count into a body's Y coordinate to read a number its
 * own script had computed, because nothing else came out of the sandbox.
 * This is that channel, capped so it cannot carry the script back out, and
 * segregated in the reply so a requested number is never read as a measured
 * one.
 */
export function note(label: string, value: number | string | number[]): void {
  if (typeof label !== "string" || !label.trim()) {
    throw new Error(`note() takes a label first, a short name for the value; got ${describeArgument(label)}`);
  }
  const ok =
    (typeof value === "number" && Number.isFinite(value)) ||
    typeof value === "string" ||
    (Array.isArray(value) && value.every((v) => typeof v === "number" && Number.isFinite(v)));
  if (!ok) {
    throw new Error(`note("${label}", ...) takes a finite number, a string or a list of numbers; got ${describeArgument(value)}`);
  }
  const chars = label.length + JSON.stringify(value).length;
  if (runState.notes.length >= NOTES_MAX || runState.notesChars + chars > NOTES_MAX_CHARS) {
    runState.notesDropped += 1;
    return;
  }
  runState.notes.push({ label: labelHere(label), value });
  runState.notesChars += chars;
}

/** The label with the imported part it was said in. */
function labelHere(label: string): string {
  const parts = runState.importing.map((frame) => frame.name).join(" > ");
  return parts ? `${parts}: ${label}` : label;
}

/** A note the language itself makes: once, however many shapes give cause for it. */
function noteOnce(label: string, value: string): void {
  const stored = labelHere(label);
  if (!runState.notes.some((said) => said.label === stored && said.value === value)) note(label, value);
}

/** @internal Hand over the notes a run made, and start the next run empty. */
export function __parcadTakeNotes(): { values: { label: string; value: number | string | number[] }[]; dropped: number } {
  const taken = { values: runState.notes, dropped: runState.notesDropped };
  runState.notes = [];
  runState.notesChars = 0;
  runState.notesDropped = 0;
  // Called once before every run to discard what a run that threw left
  // behind; the brief is the other such leaving, and `build` consumes it.
  runState.declaredBrief = undefined;
  runState.briefCalled = false;
  runState.jointGapMm = undefined;
  runState.cutsMarked = 0;
  runState.importing = [];
  runState.importCallStack = undefined;
  runState.topLevelDeclared = false;
  runState.declaredVariants = undefined;
  runState.loadedFiles = new Map();
  runState.filesRunning = [];
  runState.fileSources = new Map();
  forgetHoles();
  return taken;
}

export { noteOnce };
