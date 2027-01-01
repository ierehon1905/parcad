/**
 * A part as the server packs it to be drawn (`viewer_pack.rs`), made ready for
 * the viewport: for the viewer in a chat, and for the page of a shared part.
 */

import { decompress } from "fzstd";

import type { EvaluationSnapshot, FaceSummary, MotionReport, Pending } from "../state";
import { bodySpans, type Bounds, type EdgeCurve, type FaceMaterial, type Geometry } from "../viewport";
import { readLines, readMesh } from "./mesh";

/** The mesh these pages read, by `viewer_pack.rs`'s name for it. */
export const MESH_FORMAT = "parcad-mesh/4";

/** What the server packs beside the mesh: `DrawnHeader` in viewer_pack.rs. */
export interface ViewedHeader {
  /** Without their points, which are the part's `lines`, one for each. */
  edges: Omit<EdgeCurve, "points">[];
  /** By kernel face number; `body` names the face's body in a part of several. */
  faces?: (FaceSummary & { material?: FaceMaterial })[];
  snapshot: Pick<EvaluationSnapshot, "bounds_min" | "bounds_max" | "volume_mm3" | "named_bodies" | "mechanism" | "movements" | "checks" | "print_layout"> & Partial<Pick<EvaluationSnapshot, "kernel_ms">>;
  /** The motions the script's checks declare, where they are not judged yet. */
  motions?: Pick<MotionReport, "body" | "turn" | "slide">[];
  /** What the snapshot does not say yet: a part drawn before it was measured has only its mesh's volume. */
  measuring?: Pending[];
}

/** Each in base64 of zstd. */
export interface PackedMesh {
  header: string;
  mesh: string;
  lines: string;
}

function bytesOf(base64: string): Uint8Array {
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
}

export function unpacked(packed: PackedMesh): { header: ViewedHeader; geometry: Geometry; bounds: Bounds } {
  const header = JSON.parse(new TextDecoder().decode(decompress(bytesOf(packed.header)))) as ViewedHeader;
  const { bounds_min, bounds_max, named_bodies: named = [] } = header.snapshot;
  const bodyOfFace = (header.faces ?? []).map((face) => named.findIndex((body) => body.name === face.body));
  const mesh = readMesh(decompress(bytesOf(packed.mesh)), (face) => bodyOfFace[face] ?? -1);
  const lines = readLines(decompress(bytesOf(packed.lines)), mesh.grid);
  const v = ([x, y, z]: [number, number, number]) => ({ x, y, z });
  return {
    header,
    geometry: {
      ...mesh,
      edges: header.edges.map((edge, i) => ({ ...edge, points: lines[i]! })),
      faceMaterials: header.faces?.map((face) => face.material),
      bodies: bodySpans(mesh.faceRuns, (face) => named[bodyOfFace[face] ?? -1]?.name),
    },
    bounds: { min: v(bounds_min), max: v(bounds_max) },
  };
}
