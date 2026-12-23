/**
 * What the marks say to the model: each pin and drawn area in words, by the
 * ids `list_entities` gives faces and edges, with points in millimetres in the
 * part's own frame.
 */

import type { VertexPoint } from "../entities";
import type { FaceSummary } from "../state";
import type { EdgeCurve } from "../viewport";
import type { Point3, Spot } from "./mark-geometry";

export interface Pin {
  kind: "pin";
  spot: Spot;
  edge?: EdgeCurve;
  corner?: VertexPoint;
}

export interface Area {
  kind: "area";
  /** Drawn round a region, or painted along a line. */
  circled: boolean;
  /** Points of the surface it covers, for what it is on and how big it is. */
  covers: Spot[];
  /** The line as drawn, in order along it: where a stroke runs, or the way round a loop. */
  along: Point3[];
}

/** At most this many faces are named for one area, the most covered first. */
const FACES_PER_AREA = 4;
/** A loop's outline is told as this many of its points, evenly round it. */
const OUTLINE_POINTS = 6;

const mm = (n: number) => (Math.abs(n) < 0.05 ? "0" : n.toFixed(1));
const point = ([x, y, z]: Point3) => `(${mm(x)}, ${mm(y)}, ${mm(z)})`;

/** The axis a direction lies along, as a sign and a letter where it is one; otherwise the vector. */
function axisOf([x, y, z]: Point3): string {
  const axes: [number, string][] = [
    [x, "x"],
    [y, "y"],
    [z, "z"],
  ];
  const main = axes.find(([v]) => Math.abs(Math.abs(v) - 1) < 1e-3);
  return main ? `${main[0] > 0 ? "+" : "−"}${main[1]}` : `(${x.toFixed(2)}, ${y.toFixed(2)}, ${z.toFixed(2)})`;
}

function faceWords(faces: readonly FaceSummary[], face: number): string {
  const summary = faces[face];
  if (!summary) return `face@${face}`;
  const { kind, direction, radius } = summary.surface;
  const shape =
    kind === "plane" && direction ? `a plane facing ${axisOf(direction)}`
    : radius !== undefined && direction ? `a ${kind} of radius ${mm(radius)} mm along ${axisOf(direction)}`
    : `a ${kind} surface`;
  const body = summary.body ? ` on body '${summary.body}'` : "";
  return `face@${face} (${shape}, ${summary.area_mm2.toFixed(1)} mm², centred at ${point(summary.centroid)} mm${body})`;
}

function edgeWords(edge: EdgeCurve): string {
  const run = edge.direction ? `a straight edge along ${axisOf(edge.direction)}` : "a curved edge";
  const body = edge.body ? ` on body '${edge.body}'` : "";
  return `${edge.id} (${run}, ${edge.length_mm.toFixed(1)} mm long, centred at ${point(edge.center)} mm${body})`;
}

function pinWords(faces: readonly FaceSummary[], pin: Pin): string {
  if (pin.corner) return `a pin on the corner at ${point(pin.corner.point)} mm`;
  if (pin.edge) return `a pin at ${point(pin.spot.point)} mm on ${edgeWords(pin.edge)}`;
  return `a pin at ${point(pin.spot.point)} mm on ${pin.spot.face === undefined ? "the part" : faceWords(faces, pin.spot.face)}`;
}

function areaWords(faces: readonly FaceSummary[], area: Area): string {
  const shares = new Map<number, number>();
  for (const spot of area.covers) if (spot.face !== undefined) shares.set(spot.face, (shares.get(spot.face) ?? 0) + 1);
  const ranked = [...shares.entries()].sort((a, b) => b[1] - a[1]).slice(0, FACES_PER_AREA);
  const low = [0, 1, 2].map((i) => Math.min(...area.covers.map((spot) => spot.point[i]!)));
  const high = [0, 1, 2].map((i) => Math.max(...area.covers.map((spot) => spot.point[i]!)));
  const centre = [0, 1, 2].map((i) => (low[i]! + high[i]!) / 2) as Point3;
  const span = [0, 1, 2].map((i) => mm(high[i]! - low[i]!)).join(" × ");
  const what = area.circled ? "a region circled" : "a stroke painted";
  const on = ranked.map(([face, n]) => `${Math.round((100 * n) / area.covers.length)} % on ${faceWords(faces, face)}`).join("; ");
  return `${what} on the surface, spanning ${span} mm (x × y × z) around ${point(centre)} mm${shape(area)}: ${on}`;
}

/** Where the line runs: a stroke from one end to the other, a loop through points round it. */
function shape(area: Area): string {
  const along = area.along;
  if (along.length < 2) return "";
  if (!area.circled) return `, drawn from ${point(along[0]!)} to ${point(along[along.length - 1]!)} mm`;
  const round = Array.from({ length: OUTLINE_POINTS }, (_, i) => along[Math.floor((i * along.length) / OUTLINE_POINTS)]!);
  return `, its outline through ${round.map(point).join(", ")} mm`;
}

/** Every mark in one passage for the model's context, numbered as the viewer numbers them. */
export function describe(marks: readonly (Pin | Area)[], faces: readonly FaceSummary[], part: string): string {
  const name = part ? `'${part}'` : "the part";
  const many = marks.length > 1;
  const listed = marks.map((mark, i) => `${i + 1}. ${mark.kind === "pin" ? pinWords(faces, mark) : areaWords(faces, mark)}`);
  return (
    `The user marked ${many ? `${marks.length} spots` : "a spot"} on ${name} in the viewer; "this", "here" or "there" in their next message most likely means ${many ? "them, by number" : "it"}. ` +
    `Ids as list_entities names them, of this build only. ${listed.join(". ")}.`
  );
}
