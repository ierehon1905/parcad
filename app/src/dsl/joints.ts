import { isObject, unknownKeys } from "../selectors";
import { describe, type PrintAxis } from "./build";
import { jointGap, type PinsAsked } from "./seams";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { cutting, upOnThePrinter } from "./shape-ops";
import { text } from "./text";

type Direction = readonly [number, number, number];

/** How tall the numbers on both sides of a cut are drawn, mm, how deep they are cut, and how thick their letters are drawn: smaller where there is less room. */
const MARK_MM = 10;
const MARK_DEEP_MM = 0.6;
const MARK_DRAWN_MM = 4 * MARK_DEEP_MM;

/** @internal A direction as the graph writes it. */
export const vector = ([x, y, z]: Direction) => ({ x, y, z });
const against = ([x, y, z]: Direction): [number, number, number] => [0 - x, 0 - y, 0 - z];

/** @internal One side of a cut with `word` in its cut face, or by a seam in the face it prints on. */
export function markedOnTheCut(side: Shape, word: string, up: [number, number, number], over: boolean, printUp: Direction | undefined): Shape {
    const outOfTheCut = over ? against(up) : up;
    const where = printUp ? { out: vector(against(printUp)), toward: vector(outOfTheCut) } : { out: vector(outOfTheCut) };
    return cutting(new Shape(([child, mark]) => ({ op: "mark", child, mark, ...where, deep: MARK_DEEP_MM }), [side, text(word, MARK_MM, MARK_DRAWN_MM)]));
  }

/** @internal The pins of a cut, each a body of its own that prints lying down. */
export function loosePins(cutShape: Shape, cut: Record<string, unknown>, pins: PinsAsked | undefined): Shape[] {
  return Array.from({ length: pins?.count ?? 0 }, (_, index) => {
    const pin = new Shape(([child]) => ({ op: "pin", child, ...cut, pins: pins!.fields(), index }), [cutShape]);
    pin.__s.printUp = pins!.lying;
    return pin;
  });
}

/**
 * Pieces that drop into pockets in a body, each printed by itself: colours
 * for a printer with one, no filament changed. Returns the bodies by name.
 *
 * - The first body gets a pocket with each other one's outline, straight up
 *   to its top, and that piece steps in from it by `gap`: the brief's
 *   `jointGapMm`, else 0.2.
 * - Draw every piece at its own size, where it sits, reaching the face it
 *   drops in through; its walls run straight along `up`, +z unless given.
 *   A rounded top edge is fine.
 * - Two pieces side by side get the gap each. Overlapping ones collide.
 * - The reply's `joints` says whether each goes in and the room it has.
 *
 * @example
 *     // a tag with a star let 2 mm into its face
 *     const tag = box(60, 40, 4).at(0, 0, 2).material({ color: "#1f3a5f" });
 *     const star = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((i) => {
 *       const reach = i % 2 ? 6 : 14;
 *       const turn = (i * Math.PI) / 5;
 *       return [reach * Math.sin(turn), reach * Math.cos(turn)];
 *     });
 *     const inlay = extrude(star, 2).at(0, 0, 3).material({ color: "#f2c14e" });
 *     return dropIn({ tag, inlay });
 */
export function dropIn<T extends Record<string, Shape>>(bodies: T, options: { up?: PrintAxis | [number, number, number]; gap?: number } = {}): T {
  const example = "dropIn({ body, coat, ear })";
  if (!isObject(bodies) || bodies instanceof Shape) {
    throw new Error(`dropIn takes the bodies as an object naming each, the one with the pockets first: ${example}; got ${describeArgument(bodies)}`);
  }
  const stray = isObject(options) ? unknownKeys(options as Record<string, unknown>, ["up", "gap"], (key) => ({ room: "gap", clearance: "gap", along: "up" })[key]) : `takes its options as an object; got ${describeArgument(options)}`;
  if (stray) throw new Error(`dropIn ${stray}: dropIn({ body, coat }, { up: "z", gap: 0.2 })`);
  const entries = Object.entries(bodies);
  const notShape = entries.find(([, shape]) => !(shape instanceof Shape));
  if (notShape) throw new Error(`dropIn's body "${notShape[0]}" is not a shape (it is ${describe(notShape[1])}); every value in it must be one`);
  if (entries.length < 2) throw new Error(`dropIn takes the body with the pockets and one piece or more: ${example}`);
  const { gap } = options;
  if (gap !== undefined && !(typeof gap === "number" && Number.isFinite(gap) && gap >= 0)) {
    throw new Error(`dropIn's gap is the room left round each piece in mm, usually 0.2; got ${describeArgument(gap)}`);
  }
  const up = options.up === undefined ? undefined : upOnThePrinter("dropIn's up", options.up);
  const room = jointGap(gap);
  const along = up && { up: { x: up[0], y: up[1], z: up[2] } };
  const [[hostName, host], ...pieces] = entries;
  const steppedIn = pieces.map(([name, piece]) => {
    const stepped = new Shape(([child]) => ({ op: "step_in", child, gap: room(), ...along }), [piece]);
    stepped.__s.printUp = piece.__s.printUp;
    return [name, stepped] as const;
  });
  const pocketed = host.cut(...pieces.map(([, piece]) => new Shape(([child]) => ({ op: "pocket_for", child, ...along }), [piece])));
  pocketed.__s.printUp = host.__s.printUp;
  return Object.fromEntries([[hostName, pocketed], ...steppedIn]) as T;
}
