import { checkSection, type SectionEntry } from "./section";
import { describeArgument } from "./selections";
import { runState } from "./state";
import { type SplitOptions } from "./types";

/** What two printed pieces push together with by hand, mm, when no brief says. */
const JOINT_GAP_MM = 0.2;

/**
 * The room between two pieces of a joint, asked for as the graph is built, so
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

/** The seam `splitAt` cuts along, as the graph carries it; `printUp` is the way the shape prints. */
export function seamOf(printUp: readonly [number, number, number] | undefined, options: SplitOptions): (() => Record<string, unknown>) | undefined {
  const stray = Object.keys(options).find((key) => !["up", "seam", "gap"].includes(key));
  if (stray !== undefined) throw new Error(`splitAt has no option "${stray}"; it takes up, seam and gap: .splitAt(0, { up: "x", seam: "puzzle" })`);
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
