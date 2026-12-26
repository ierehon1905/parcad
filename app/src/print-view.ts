/**
 * The part as it prints: every piece standing on the printer's bed, the way
 * up it goes. The other look at the same part is the model, as it is used.
 *
 * The host works out the pieces, their poses and what the bed takes
 * (`print_layout.rs`), and the 3MF is laid out by the same answer; this only
 * draws it, in the window and in a chat alike.
 */

import * as THREE from "three";

import { tokenColor } from "./scene-tokens";
import type { Stage, Viewport } from "./viewport";

type Vec3 = [number, number, number];

/** `EvaluationSnapshot.print_layout`. */
export interface PrintLayout {
  bed: { name: string; x: number; y: number; z: number; stated: boolean };
  /** The middle of each bed's top. */
  beds: Vec3[];
  pieces: {
    name: string;
    /** Empty for a part in one solid. */
    bodies: string[];
    size: Vec3;
    /** Row-major 4×4, as `Viewport.setBodyPose` takes. */
    pose: number[];
    over_by?: string;
    /** Its script leaves nothing flat of it on the bed: it has no `.printedUp()` and is laid on its largest flat side, or it stands on an edge. */
    on_edge?: "laid_flat" | "on_edge";
  }[];
}

/** The piece a body prints as; the only one, for a part in one solid. */
export function pieceOf({ pieces }: PrintLayout, body: string | undefined) {
  return pieces.find((piece) => piece.bodies.length === 0 || (body !== undefined && piece.bodies.includes(body)));
}

/** The most pieces named in a sentence; the rest are counted. */
const MOST_NAMED = 4;

/**
 * What a person is told of the pieces that lie flat for want of a way up, and
 * of those that stand on an edge: a line for each of the two that has any.
 */
export function onEdge({ pieces }: PrintLayout): { words: string; bodies: string[] }[] {
  return (["laid_flat", "on_edge"] as const).flatMap((how) => {
    const those = pieces.filter((piece) => piece.on_edge === how);
    return those.length ? [{ words: onEdgeWords(those, how), bodies: those.flatMap((piece) => piece.bodies) }] : [];
  });
}

function onEdgeWords(those: PrintLayout["pieces"], how: "laid_flat" | "on_edge"): string {
  const names = those.slice(0, MOST_NAMED).map((piece) => (piece.bodies.length ? piece.name : "the part"));
  if (those.length > MOST_NAMED) names.push(`${those.length - MOST_NAMED} more`);
  const which = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : names[0]!;
  return how === "laid_flat" ? `No way up given for ${which}: laid on the largest flat side` : `On an edge on the bed: ${which}`;
}

const PLATE_MM = 3;
/** How much of the bed's width a view keeps in sight around a small part, so it reads as a bed. */
const BED_IN_VIEW = 0.5;

/** Stand the part's bodies on the bed, leaving out what is not printed and what the person hid. */
export function standOnBed(viewport: Viewport, layout: PrintLayout, bodies: readonly string[], hidden: ReadonlySet<string>) {
  for (const body of bodies) {
    const piece = pieceOf(layout, body);
    viewport.setBodyHidden(body, !piece || hidden.has(body));
    viewport.setBodyPose(body, piece?.pose);
    viewport.setBodyColor(body, piece?.over_by === undefined ? undefined : tokenColor("--color-bad"));
  }
  viewport.setStage(bedsOf(layout));
}

/** Put the part back as it is drawn, `hidden` bodies left out. */
export function standAsDrawn(viewport: Viewport, bodies: readonly string[], hidden: ReadonlySet<string>) {
  viewport.setStage();
  for (const body of bodies) {
    viewport.setBodyPose(body);
    viewport.setBodyColor(body);
    viewport.setBodyHidden(body, hidden.has(body));
  }
}

function bedsOf({ bed, beds }: PrintLayout): Stage {
  const object = new THREE.Group();
  const box = new THREE.Box3();
  const inView = new THREE.Box3();
  const size = new THREE.Vector3(bed.x, bed.y, PLATE_MM);
  const plate = new THREE.BoxGeometry(size.x, size.y, size.z);
  const surface = new THREE.MeshStandardMaterial({ color: tokenColor("--color-print-bed"), roughness: 0.92, metalness: 0 });
  const rim = new THREE.LineBasicMaterial({ color: tokenColor("--color-print-bed-line") });
  for (const [x, y, z] of beds) {
    const middle = new THREE.Vector3(x, y, z - PLATE_MM / 2 - 0.02);
    const mesh = new THREE.Mesh(plate, surface);
    mesh.position.copy(middle);
    mesh.receiveShadow = true;
    const edges = new THREE.LineSegments(new THREE.EdgesGeometry(plate), rim);
    edges.position.copy(middle);
    const lines = squares(bed, rim);
    lines.position.set(x, y, z - 0.01);
    object.add(mesh, edges, lines);
    box.union(new THREE.Box3().setFromCenterAndSize(middle, size));
    inView.union(new THREE.Box3().setFromCenterAndSize(middle, new THREE.Vector3(size.x * BED_IN_VIEW, size.y * BED_IN_VIEW, PLATE_MM)));
  }
  object.traverse((child) => (child.raycast = () => {}));
  return { object, box, inView };
}

/** The bed's own grid, 32 mm a square, which says how big a piece is without a number. */
function squares({ x: wide, y: deep }: { x: number; y: number }, material: THREE.Material): THREE.LineSegments {
  const step = 32;
  const points: number[] = [];
  for (let x = -Math.floor(wide / 2 / step) * step; x < wide / 2; x += step) points.push(x, -deep / 2, 0, x, deep / 2, 0);
  for (let y = -Math.floor(deep / 2 / step) * step; y < deep / 2; y += step) points.push(-wide / 2, y, 0, wide / 2, y, 0);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(points, 3));
  return new THREE.LineSegments(geometry, material);
}
