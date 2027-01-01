/** What the kernel answers, in the shape the viewport draws. */

import type * as S from "./state";
import { bodySpans, type EdgeCurve, type FaceMaterial, type Geometry } from "./viewport";

/** The snapshot's bounds in the shape the viewport and the section take. */
export function boundsOf(snapshot: S.EvaluationSnapshot): S.Bounds {
  const v = ([x, y, z]: [number, number, number]) => ({ x, y, z });
  return { min: v(snapshot.bounds_min), max: v(snapshot.bounds_max) };
}

/** An evaluation's mesh in the shape the viewport draws. */
export function geometryOf(result: S.Evaluated): Geometry {
  const faces = result.faces;
  return {
    positions: result.positions instanceof Float32Array ? result.positions : new Float32Array(result.positions),
    normals: result.normals instanceof Float32Array ? result.normals : new Float32Array(result.normals),
    indices: result.indices instanceof Uint32Array ? result.indices : new Uint32Array(result.indices),
    edges: result.edges,
    faceRuns: result.face_runs,
    faceMaterials: faces?.map((face) => face.material),
    bodies:
      result.snapshot.named_bodies && result.face_runs && faces
        ? bodySpans(result.face_runs, (face) => faces[face]?.body)
        : undefined,
  };
}

/** One body of a part still being built, as the kernel hands it over. */
export interface ArrivingBody {
  name: string;
  material: FaceMaterial | null;
  edges: EdgeCurve[];
  positions: Float32Array;
  normals: Float32Array;
  indices: Uint32Array;
}

/** Such a body as the viewport draws it: all one face, since its face numbers are the finished part's to give. */
export function bodyGeometry(body: ArrivingBody): Geometry {
  return {
    ...body,
    faceRuns: [{ face: 0, start: 0, count: body.indices.length / 3 }],
    faceMaterials: [body.material ?? undefined],
  };
}
