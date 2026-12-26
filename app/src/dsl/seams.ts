// The lines a part is cut along, and pins across a flat cut: docs/ARCHITECTURE.md, "A seam is the user's line" and "Pins, numbers and pieces that drop in".

import { checkSection, type SectionEntry } from "./section";
import { isObject, list, unknownKeys } from "../selectors";
import { describeArgument } from "./selections";
import { runState } from "./state";
import { unit3, type V3 } from "./text-layout";
import { type SplitOptions } from "./types";

/** What two printed pieces push together with by hand, mm, when no brief says. */
const JOINT_GAP_MM = 0.2;

/**
 * @internal The room between two pieces of a joint, asked for as the graph is built, so
 * a brief may come after the joint it sizes. An importer's word wins over an
 * imported part's: one printer prints them both.
 */
export function jointGap(own: number | undefined): () => number {
  if (own !== undefined) return () => own;
  const frames = [...runState.importing];
  return () => runState.jointGapMm ?? frames.find((frame) => frame.jointGapMm !== undefined)?.jointGapMm ?? JOINT_GAP_MM;
}

/** A line drawn once for a face `face` mm across, which the kernel scales and repeats over the one it measures (`Sized` in `seam.rs`). */
interface ReadySeam {
  line: SectionEntry[];
  sized: { face: number; every: number; at_least: number; runs_on?: [number, number] };
}

/** One knob to about this much cut face, and none where its neck would be a few beads wide. */
const KNOBS = { every: 55, at_least: 10 };

/**
 * The seams a script may name. A new one is an entry here and in
 * `eval/seams.json`: nothing below the DSL knows any of them.
 */
const READY_SEAMS = {
  /** A jigsaw piece's edge: one smooth curve from side to side. */
  puzzle: {
    line: [{ spline: [[1.5, -25.5], [-1.5, -18], [-1, -10], [2.5, -6], [6, -7.5], [11.5, -9.5], [17, -6.5], [19, 0], [17, 6.5], [11.5, 9.5], [6, 7.5], [2.5, 6], [-1, 10], [-1.5, 18], [1.5, 25.5]] }],
    sized: { face: 51, ...KNOBS, runs_on: [1.5, 8.5] },
  },
  /** A dovetail with rounded corners between straight shoulders. */
  dovetail: {
    line: [[0, -50], { at: [0, -16], round: 5 }, { at: [28, -25], round: 5 }, { at: [28, 25], round: 5 }, { at: [0, 16], round: 5 }, [0, 50]],
    sized: { face: 100, ...KNOBS },
  },
} satisfies Record<string, ReadySeam>;

export type ReadySeamName = keyof typeof READY_SEAMS;

const readySeam = (name: string): ReadySeam | undefined => (Object.hasOwn(READY_SEAMS, name) ? READY_SEAMS[name as ReadySeamName] : undefined);
const NAMES = Object.keys(READY_SEAMS).map((name) => `"${name}"`).join(", ");

/** @internal The seam `splitAt` cuts along, as the graph carries it; `printUp` is the way the shape prints. */
export function seamOf(printUp: readonly [number, number, number] | undefined, options: SplitOptions): (() => Record<string, unknown>) | undefined {
  const stray = Object.keys(options).find((key) => !["up", "seam", "gap", "pins", "mark"].includes(key));
  if (stray !== undefined) throw new Error(`splitAt has no option "${stray}"; it takes up, seam, gap, pins and mark: .splitAt(0, { up: "x", seam: "puzzle" })`);
  const { seam, gap } = options;
  if (seam === undefined) {
    if (gap !== undefined) throw new Error('splitAt: gap is the room left along a seam; give the seam too: .splitAt(0, { up: "x", seam: "puzzle", gap: 0.2 })');
    return undefined;
  }
  if (gap !== undefined && !(typeof gap === "number" && Number.isFinite(gap) && gap >= 0)) {
    throw new Error(`splitAt: gap is the room left between the halves in mm, usually 0.2; got ${describeArgument(gap)}`);
  }
  const example = `${NAMES}, or your own line of [out, across] points: [[0, -9], { spline: [[-1, -6], [4, -3], [9, 0], [4, 3], [-1, 6]] }, [0, 9]]`;
  const ready = typeof seam === "string" ? readySeam(seam) : undefined;
  const line = ready?.line ?? seam;
  if (!Array.isArray(line)) {
    throw new Error(`splitAt: seam is ${example}; got ${describeArgument(seam)}`);
  }
  const asDrawn = printUp === undefined || (printUp[0] === 0 && printUp[1] === 0 && printUp[2] === 1);
  const drawn = {
    line: checkSection(line, "splitAt's seam", example, true),
    ...(ready && { sized: ready.sized }),
  };
  const room = jointGap(gap);
  return () => ({ ...drawn, gap: room(), ...(!asDrawn && { depth: { x: printUp[0], y: printUp[1], z: printUp[2] } }) });
}

const PIN_KEYS = ["count", "across", "deep", "outline", "gap"];

/** The loose pins a cut asks for: `fields` is read when the graph is built, once every brief has spoken. */
export interface PinsAsked {
  count: number;
  /** The way up each prints. */
  lying: V3;
  fields: () => Record<string, unknown>;
}

/** @internal The loose pins of a cut out of the plane `up`, as the graph carries them. */
export function pinsOf(up: V3, options: SplitOptions): PinsAsked | undefined {
  if (options.pins === undefined) return undefined;
  const example = "how many loose pins, pins: 2, or their sizes too, pins: { count: 2, across: 8, deep: 16 }";
  const given = typeof options.pins === "number" ? { count: options.pins } : options.pins;
  if (!isObject(given)) throw new Error(`splitAt: pins is ${example}; got ${describeArgument(options.pins)}`);
  const stray = unknownKeys(given, PIN_KEYS, (key) => ({ diameter: "across", width: "across", size: "across", depth: "deep", length: "deep", room: "gap", number: "count" })[key]);
  if (stray) throw new Error(`splitAt's pins ${stray}. It takes ${list(PIN_KEYS)}.`);
  if (options.seam !== undefined) throw new Error("splitAt: a seam locks the halves by itself and pins keep a flat cut in line; leave one of the two out");
  const { count, across, deep, outline, gap } = given;
  if (!(Number.isInteger(count) && count >= 1 && count <= 12)) throw new Error(`splitAt: pins is ${example}, 1 to 12 of them; got ${describeArgument(count)}`);
  for (const [name, size] of [["across", across], ["deep", deep]] as const) {
    if (size !== undefined && !(typeof size === "number" && Number.isFinite(size) && size > 0)) {
      throw new Error(`splitAt: a pin's ${name} is mm, above zero; got ${describeArgument(size)}`);
    }
  }
  if (outline !== undefined && across !== undefined) throw new Error("splitAt: a pin's outline has its own size, so leave `across` out");
  if (gap !== undefined && !(typeof gap === "number" && Number.isFinite(gap) && gap >= 0)) {
    throw new Error(`splitAt: a pin's gap is the room left round it in mm, usually 0.2; got ${describeArgument(gap)}`);
  }
  const drawn = outline === undefined ? undefined : checkSection(outline, "a pin's outline", "[[-4, -3], [4, -3], [4, 3], [-4, 3]]");
  // As near upright as the cut lets it lie, so an outline reads the way it is seen from outside.
  const lying: V3 = Math.abs(up[2]) > 1 - 1e-6 ? [0, 1, 0] : unit3([0 - up[0] * up[2], 0 - up[1] * up[2], 1 - up[2] * up[2]]);
  const room = jointGap(gap);
  const fields = () => ({
    count,
    ...(across !== undefined && { across }),
    ...(deep !== undefined && { deep }),
    ...(drawn && { outline: drawn }),
    gap: room(),
    lying: { x: lying[0], y: lying[1], z: lying[2] },
  });
  return { count, lying, fields };
}

/** @internal The word both sides of a cut carry, the next number when the script leaves it to us. */
export function markOf(options: SplitOptions): string | undefined {
  const { mark } = options;
  if (mark === undefined) return undefined;
  if (typeof mark === "string" && mark.trim()) return mark;
  if (mark !== true) throw new Error(`splitAt: mark is true for the next number, or your own word: mark: "A"; got ${describeArgument(mark)}`);
  runState.cutsMarked += 1;
  const number = String(runState.cutsMarked);
  // Turned over, a 6 is a 9: a dot says which way up it stands.
  return /^[69]+$/.test(number) ? `${number}.` : number;
}
