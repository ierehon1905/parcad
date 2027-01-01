// ---------------------------------------------------------------------------
// Inch screws, in millimetres, read by the same helpers as the metric ones.
// ---------------------------------------------------------------------------

/** One inch screw's sizes, mm. `free` is what ASME B18.2.8 calls loose. */
interface InchFastener {
  diameter: number;
  close: number;
  normal: number;
  free: number;
  /** A socket head cap screw's head, and the counterbore drilled for it. */
  head: number;
  counterbore: number;
  /** An 82° flat head at its cone's sharp edge, the widest allowed. */
  csink: number;
  /** By threads per inch, the coarse one first. */
  threads: Record<number, { series: "UNC" | "UNF"; tap: number }>;
}

/**
 * Inch screws by nominal size, #2 to 1/2. Clearance is ASME B18.2.8; `head`,
 * `counterbore` and `csink` are ASME B18.3; threads are ASME B1.1 with the
 * number, letter or fraction drill usual for each. Every number was read in at
 * least two tables that reproduce those paid standards.
 */
const INCH_FASTENERS: Record<string, InchFastener> = {
  "#2": { diameter: 2.1844, close: 2.39, normal: 2.58, free: 2.98, head: 3.56, counterbore: 4.76, csink: 5.0, threads: { 56: { series: "UNC", tap: 1.78 } } },
  "#4": { diameter: 2.8448, close: 3.05, normal: 3.24, free: 3.64, head: 4.65, counterbore: 5.56, csink: 6.48, threads: { 40: { series: "UNC", tap: 2.26 } } },
  "#6": { diameter: 3.5052, close: 3.9, normal: 4.3, free: 4.7, head: 5.74, counterbore: 7.14, csink: 7.8, threads: { 32: { series: "UNC", tap: 2.71 } } },
  "#8": { diameter: 4.1656, close: 4.56, normal: 4.96, free: 5.36, head: 6.86, counterbore: 7.94, csink: 9.12, threads: { 32: { series: "UNC", tap: 3.45 } } },
  "#10": { diameter: 4.826, close: 5.22, normal: 5.62, free: 6.02, head: 7.92, counterbore: 9.53, csink: 10.44, threads: { 24: { series: "UNC", tap: 3.8 }, 32: { series: "UNF", tap: 4.04 } } },
  "1/4": { diameter: 6.35, close: 6.75, normal: 7.14, free: 7.54, head: 9.53, counterbore: 11.11, csink: 13.49, threads: { 20: { series: "UNC", tap: 5.11 }, 28: { series: "UNF", tap: 5.41 } } },
  "5/16": { diameter: 7.9375, close: 8.33, normal: 8.73, free: 9.13, head: 11.91, counterbore: 13.49, csink: 16.66, threads: { 18: { series: "UNC", tap: 6.53 }, 24: { series: "UNF", tap: 6.91 } } },
  "3/8": { diameter: 9.525, close: 9.92, normal: 10.32, free: 10.72, head: 14.27, counterbore: 15.88, csink: 19.84, threads: { 16: { series: "UNC", tap: 7.94 }, 24: { series: "UNF", tap: 8.43 } } },
  "1/2": { diameter: 12.7, close: 13.49, normal: 14.29, free: 15.48, head: 19.05, counterbore: 20.64, csink: 23.83, threads: { 13: { series: "UNC", tap: 10.72 }, 20: { series: "UNF", tap: 11.51 } } },
};

/** An inch size as people write it: `1/4-20`, `1/4"-20 UNC`, `#6-32`, `6-32`, `No. 6`. One capturing group, so a longer pattern can hold it. */
const INCH_SIZE = `(?:#\\s*\\d+|no\\.?\\s*\\d+|\\d+/\\d+\\s*(?:"|”|″|in(?:ch)?\\b)?|\\d+(?=\\s*-\\s*\\d))(?:\\s*-\\s*\\d+)?(?:\\s*UN[CF]\\b)?`;

const PARTS = /^(?:#|no\.?)?\s*(\d+(?:\/\d+)?)\s*(?:"|”|″|in(?:ch)?)?\s*(?:-\s*(\d+))?\s*(UN[CF])?$/i;

/** An inch screw by name: its sizes, and its thread where the name says which. */
interface InchScrew extends InchFastener {
  /** `"1/4"`, `"#8"`. */
  size: string;
  /** `"1/4-20"`, where the name gives the thread. */
  thread?: { name: string; pitch: number; tap: number; series: "UNC" | "UNF" };
}

/** Every thread of a size, as a refusal lists them: `"1/4-20" (UNC)`. */
function threadsOf(size: string): string {
  const threads = Object.entries(INCH_FASTENERS[size].threads);
  return threads.map(([perInch, { series }]) => `"${size}-${perInch}" (${series})`).join(" or ");
}

/** Read an inch size. `undefined` is a name that is not one, or a size not listed; a thread the size does not have is refused. */
function inchScrew(written: string): InchScrew | undefined {
  if (!new RegExp(`^\\s*${INCH_SIZE}\\s*$`, "i").test(written)) return undefined;
  const [, number, perInch, series] = PARTS.exec(written.trim()) ?? [];
  const size = number?.includes("/") ? number : `#${number}`;
  if (!Object.prototype.hasOwnProperty.call(INCH_FASTENERS, size)) return undefined;
  const entry = INCH_FASTENERS[size];
  if (perInch === undefined && series === undefined) return { ...entry, size };
  const found = Object.entries(entry.threads).find(
    ([count, thread]) => (perInch === undefined || Number(count) === Number(perInch)) && (series === undefined || thread.series === series.toUpperCase()),
  );
  if (!found) throw new Error(`no thread data for ${written.trim()}: parcad has ${size} as ${threadsOf(size)}`);
  const [count, thread] = found;
  return { ...entry, size, thread: { name: `${size}-${count}`, pitch: 25.4 / Number(count), ...thread } };
}

/** Why an inch size with no thread cannot be tapped or threaded, naming the threads it comes in. */
function needsAThread(size: string): string {
  return `"${size}" does not say which thread: write ${threadsOf(size)}`;
}

/** Every inch size with its threads, for a refusal that lists what there is. */
function inchSizes(): string[] {
  return Object.entries(INCH_FASTENERS).flatMap(([size, { threads }]) => Object.keys(threads).map((perInch) => `${size}-${perInch}`));
}

export { INCH_FASTENERS, INCH_SIZE, inchScrew, inchSizes, needsAThread };
