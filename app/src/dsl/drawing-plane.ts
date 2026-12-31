/**
 * The plane something is drawn on: the `on` of `extrude`, `ngon`,
 * `surfaceExtrude`, `text` and `svgPath`. A plane is a frame, and the axis
 * letters name three of them. Why it is spelled this way: docs/PERCEPTION.md §53.
 */
import { isObject, list, spelled, unknownKeys } from "../selectors";
import { note } from "./brief";
import { Frame, frame } from "./frames";
import { describeArgument } from "./selections";
import { type Shape } from "./shape";
import { runState } from "./state";

const NAMED_PLANES = {
  XY: () => frame(),
  XZ: () => frame().facing("front"),
  YZ: () => frame().facing("right"),
};
type PlaneName = keyof typeof NAMED_PLANES;
type DrawingPlane = PlaneName | Frame;

/** What a plane is called elsewhere. CAD languages give the side words different planes, so they are answered, not read. */
const PLANE_MEANT = new Map<string, PlaneName>([
  ...["xy", "yx", "top", "bottom"].map((name) => [name, "XY"] as const),
  ...["xz", "zx", "front", "back"].map((name) => [name, "XZ"] as const),
  ...["yz", "zy", "left", "right"].map((name) => [name, "YZ"] as const),
]);

/** An outline drawn on the plane square to an axis is extruded along that axis. */
const PLANE_ACROSS = new Map<string, PlaneName>([
  ["x", "YZ"],
  ["y", "XZ"],
  ["z", "XY"],
]);

const PLANE_KEYS = ["plane", "from", "side", "view"];
const AXIS_KEYS = ["axis", "along", "direction"];

/** The frame a plane is, or nothing when `on` is no plane. */
function planeFrame(on: unknown): Frame | undefined {
  if (on instanceof Frame) return on;
  return typeof on === "string" && Object.hasOwn(NAMED_PLANES, on) ? NAMED_PLANES[on as PlaneName]() : undefined;
}

/** The shape as it was drawn, in XY and centred on z = 0, carried to its plane. */
function drawnOn(shape: Shape, on: DrawingPlane | undefined, maker: string): Shape {
  if (on === undefined) return shape;
  const plane = planeFrame(on);
  if (plane) return shape.in(plane);
  const meant = planeMeant(on);
  throw new Error(
    `${maker}'s \`on\` is the plane the outline is drawn on: "XY", "XZ" (x right, z up), "YZ" (y right, z up), or a frame such as part.face("top"); got ${describeArgument(on)}.${meant ? ` Write { on: "${meant}" }.` : ""}`,
  );
}

function planeMeant(value: unknown): PlaneName | undefined {
  return typeof value === "string" ? PLANE_MEANT.get(value.toLowerCase()) : undefined;
}

function planeAcross(axis: unknown): PlaneName | undefined {
  return typeof axis === "string" ? PLANE_ACROSS.get(axis.toLowerCase().replace(/^[+-]/, "")) : undefined;
}

/** The options nobody reads, each with the one it was meant to be. */
function strayKeys(options: object, known: string[], maker: string): string | undefined {
  const stray = unknownKeys(options as Record<string, unknown>, known, (key, value) => {
    if (PLANE_KEYS.includes(key)) return spelled("on", planeMeant(value) ?? value);
    if (AXIS_KEYS.includes(key)) return spelled("on", planeAcross(value));
    return undefined;
  });
  return stray && `${maker}'s options object ${stray}; its keys are ${list(known.map((key) => `\`${key}\``))}.`;
}

/** Says in the reply's notes that an option was ignored: parts saved before it was checked still build as they did. */
function noteStrayKeys(options: object, known: string[], maker: string): void {
  const stray = strayKeys(options, known, maker);
  const label = "ignored, and may be refused later";
  if (stray && !runState.notes.some((said) => said.label === label && said.value === stray)) note(label, stray);
}

/** A point written `{ y: 0, z: 40 }` names the plane it is drawn on, so the refusal gives that plane back. */
function refuseNamedPoints(outline: unknown, on: DrawingPlane | undefined, what: string): void {
  const { rewritten, axes, exact } = pairedPoints(outline);
  if (axes === undefined) return;
  const [across, up] = axes;
  const pair = `[${across}, ${up}]`;
  const plane = axes.toUpperCase();
  const points = exact ? `Write ${JSON.stringify(rewritten)}` : `Write each point as ${pair}`;
  const upright = ` with { on: "${plane}" }, which draws the outline in ${across} and ${up}, so nothing is turned afterwards`;
  const where = on instanceof Frame ? ", in the frame's own x and y" : plane === (on ?? "XY") ? "" : upright;
  throw new Error(`${what}'s point is a pair, ${pair}. ${points}${where}.`);
}

/** The outline with its named points as pairs, the axes they name, and whether it can be written back whole. */
function pairedPoints(outline: unknown): { rewritten: unknown; axes: string | undefined; exact: boolean } {
  const named = new Set<string>();
  let drawsCurve = false;
  const paired = (value: unknown): unknown => {
    if (typeof value === "function") drawsCurve = true;
    if (Array.isArray(value)) return value.map(paired);
    if (!isObject(value)) return value;
    const axes = Object.keys(value).sort().join("");
    if (["xy", "xz", "yz"].includes(axes)) {
      named.add(axes);
      return [value[axes[0]], value[axes[1]]];
    }
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, paired(inner)]));
  };
  const rewritten = paired(outline);
  const [axes] = named;
  return { rewritten, axes, exact: !drawsCurve && named.size === 1 };
}

export { drawnOn, noteStrayKeys, planeFrame, refuseNamedPoints, strayKeys };
