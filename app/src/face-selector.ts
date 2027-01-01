/**
 * The shortest unique `.faces({ ... })` query that names one face of a body,
 * for the viewport's face inspector.
 *
 * Evaluates predicates in the same order the kernel does (`selector_eval.rs`):
 * filters (`on`, `surface`, `facing`, `parallel`) first, then local `at`
 * extrema over the surviving faces' centroids. Refuses when no exact query
 * singles the face out, rather than suggesting an ambiguous one.
 */

import type { FaceSummary } from "./state";

const AXES = ["x", "y", "z"] as const;
/** Matches `PARALLEL_TOLERANCE` in `crates/parcad-occt/src/backend/selectors.rs`. */
const PARALLEL_TOLERANCE = 1 - 1e-6;
/** How near an extreme the face must be: inside the kernel's `EXTREME_TOLERANCE_MM` (1e-5), or the kernel drops it. */
const OWN_EXTREME_EPSILON = 5e-6;
/** How near one another face counts as sharing it: 10× looser than the kernel, so a near-tie is never called unique. */
const RIVAL_EXTREME_EPSILON = 1e-4;

type SurfaceKind = "plane" | "cylinder" | "cone" | "sphere" | "torus" | "bspline";
type AxisName = (typeof AXES)[number];
type Cardinal = "+x" | "-x" | "+y" | "-y" | "+z" | "-z";

interface FaceQueryCandidate {
  on?: string;
  surface?: SurfaceKind;
  facing?: Cardinal;
  parallel?: AxisName;
  at?: Partial<Record<AxisName, "min" | "max">>;
}

const SURFACE_KIND: Record<string, SurfaceKind | undefined> = {
  plane: "plane",
  cylinder: "cylinder",
  cone: "cone",
  sphere: "sphere",
  torus: "torus",
  nurbs: "bspline",
};

function unit(v: readonly [number, number, number]): [number, number, number] | undefined {
  const len = Math.hypot(v[0], v[1], v[2]);
  return len > 1e-12 ? [v[0] / len, v[1] / len, v[2] / len] : undefined;
}

function cardinalFacing(face: FaceSummary): { label: Cardinal; axis: number; sign: 1 | -1 } | undefined {
  if (face.surface.kind !== "plane" || !face.surface.direction) return undefined;
  const d = unit(face.surface.direction);
  if (!d) return undefined;
  for (let axis = 0; axis < 3; axis++) {
    if (Math.abs(d[axis]!) >= PARALLEL_TOLERANCE) {
      const sign: 1 | -1 = d[axis]! > 0 ? 1 : -1;
      return { label: `${sign > 0 ? "+" : "-"}${AXES[axis]!}` as Cardinal, axis, sign };
    }
  }
  return undefined;
}

function cardinalParallel(face: FaceSummary): { label: AxisName; axis: number } | undefined {
  const kind = face.surface.kind;
  if ((kind !== "cylinder" && kind !== "cone" && kind !== "torus") || !face.surface.direction) {
    return undefined;
  }
  const d = unit(face.surface.direction);
  if (!d) return undefined;
  for (let axis = 0; axis < 3; axis++) {
    if (Math.abs(d[axis]!) >= PARALLEL_TOLERANCE) {
      return { label: AXES[axis]!, axis };
    }
  }
  return undefined;
}

function matchesFacing(candidate: FaceSummary, axis: number, sign: 1 | -1): boolean {
  const kind = candidate.surface.kind;
  if (kind === "plane") {
    if (!candidate.surface.direction) return false;
    const d = unit(candidate.surface.direction);
    return d !== undefined && d[axis]! * sign >= PARALLEL_TOLERANCE;
  }
  // A flat B-spline or untyped surface can carry a planar normal in the kernel
  // that `FaceSummary` does not report, so treat it conservatively as a match
  // unless `surface: "plane"` also filters it out.
  return kind === "nurbs" || kind === "other";
}

function matchesParallel(candidate: FaceSummary, axis: number): boolean {
  const kind = candidate.surface.kind;
  if ((kind !== "cylinder" && kind !== "cone" && kind !== "torus") || !candidate.surface.direction) {
    return false;
  }
  const d = unit(candidate.surface.direction);
  return d !== undefined && Math.abs(d[axis]!) >= PARALLEL_TOLERANCE;
}

function shortestAt(
  face: FaceSummary,
  surviving: readonly FaceSummary[],
  preferredAxis?: number,
): Partial<Record<AxisName, "min" | "max">> | undefined {
  const span = AXES.map((_, axis) => {
    let min = Infinity;
    let max = -Infinity;
    for (const candidate of surviving) {
      const value = candidate.centroid[axis]!;
      if (value < min) min = value;
      if (value > max) max = value;
    }
    return { min, max };
  });

  const axisOrder =
    preferredAxis === undefined
      ? [0, 1, 2]
      : [preferredAxis, ...[0, 1, 2].filter((a) => a !== preferredAxis)];
  const choices: Array<{ axis: number; extreme: "min" | "max"; value: number }> = [];
  for (const axis of axisOrder) {
    if (Math.abs(face.centroid[axis]! - span[axis]!.max) <= OWN_EXTREME_EPSILON) {
      choices.push({ axis, extreme: "max", value: span[axis]!.max });
    }
    if (Math.abs(face.centroid[axis]! - span[axis]!.min) <= OWN_EXTREME_EPSILON) {
      choices.push({ axis, extreme: "min", value: span[axis]!.min });
    }
  }
  if (choices.length === 0) return undefined;

  const isUnique = (picked: typeof choices) => {
    let hits = 0;
    for (const candidate of surviving) {
      if (picked.every((c) => Math.abs(candidate.centroid[c.axis]! - c.value) <= RIVAL_EXTREME_EPSILON)) {
        hits++;
        if (hits > 1) return false;
      }
    }
    return hits === 1;
  };

  for (let size = 1; size <= 3; size++) {
    const found = findAtSubset(choices, size, 0, [], isUnique);
    if (found) {
      const at: Partial<Record<AxisName, "min" | "max">> = {};
      for (const item of found) at[AXES[item.axis]!] = item.extreme;
      return at;
    }
  }
  return undefined;
}

function findAtSubset<T extends { axis: number }>(
  choices: readonly T[],
  targetSize: number,
  start: number,
  current: T[],
  isUnique: (picked: T[]) => boolean,
): T[] | undefined {
  if (current.length === targetSize) {
    return isUnique(current) ? [...current] : undefined;
  }
  for (let i = start; i < choices.length; i++) {
    const choice = choices[i]!;
    if (current.some((c) => c.axis === choice.axis)) continue;
    current.push(choice);
    const hit = findAtSubset(choices, targetSize, i + 1, current, isUnique);
    current.pop();
    if (hit) return hit;
  }
  return undefined;
}

function formatFaceQuery(q: FaceQueryCandidate): string {
  const parts: string[] = [];
  if (q.on !== undefined) parts.push(`on: ${JSON.stringify(q.on)}`);
  if (q.surface !== undefined) parts.push(`surface: ${JSON.stringify(q.surface)}`);
  if (q.facing !== undefined) parts.push(`facing: ${JSON.stringify(q.facing)}`);
  if (q.parallel !== undefined) parts.push(`parallel: ${JSON.stringify(q.parallel)}`);
  if (q.at !== undefined) {
    const axes = AXES.filter((a) => q.at![a] !== undefined).map(
      (a) => `${a}: ${JSON.stringify(q.at![a])}`,
    );
    parts.push(`at: { ${axes.join(", ")} }`);
  }
  return `{ ${parts.join(", ")} }`;
}

/**
 * Derive the shortest unique `FaceQuery` object literal accepted by
 * `.faces(...)` (and `.shell(t, { open })`) for `face` within its body.
 */
export function suggestFaceSelector(
  face: FaceSummary,
  all: readonly FaceSummary[],
): string | undefined {
  const pool = all.filter((candidate) => candidate.body === face.body);
  if (pool.length === 0) return undefined;

  const uniqueTags = [...new Set(face.tags ?? [])];
  const onOptions: Array<string | undefined> = [undefined, ...uniqueTags];
  const surfaceKind = SURFACE_KIND[face.surface.kind];
  const surfaceOptions: Array<SurfaceKind | undefined> = surfaceKind ? [undefined, surfaceKind] : [undefined];
  const facing = cardinalFacing(face);
  const facingOptions: Array<typeof facing> = facing ? [undefined, facing] : [undefined];
  const parallel = cardinalParallel(face);
  const parallelOptions: Array<typeof parallel> = parallel ? [undefined, parallel] : [undefined];

  let best: { query: FaceQueryCandidate; score: [number, number, number, number, number] } | undefined;

  const consider = (
    query: FaceQueryCandidate,
    filters: number,
    atAxes: number,
    narrowed: boolean,
    penalty: number,
  ) => {
    const total = filters + atAxes;
    if (total === 0) return;
    // Prefer purely structural queries (no `at`) over positional ones; when `at`
    // is needed, prefer scoping it with filters that actually narrow the pool
    // (e.g. `{ facing: "+z", at: { z: "max" } }` over bare `{ at: { z: "max" } }`).
    const score: [number, number, number, number, number] = [
      atAxes > 0 ? 1 : 0,
      atAxes > 0 && !narrowed ? 1 : 0,
      total,
      atAxes,
      penalty,
    ];
    if (!best) {
      best = { query, score };
      return;
    }
    for (let i = 0; i < score.length; i++) {
      if (score[i]! !== best.score[i]!) {
        if (score[i]! < best.score[i]!) best = { query, score };
        return;
      }
    }
  };

  for (const on of onOptions) {
    for (const surface of surfaceOptions) {
      for (const f of facingOptions) {
        for (const p of parallelOptions) {
          const surviving = pool.filter((candidate) => {
            if (on !== undefined && !candidate.tags?.includes(on)) return false;
            if (surface !== undefined && SURFACE_KIND[candidate.surface.kind] !== surface) return false;
            if (f !== undefined && !matchesFacing(candidate, f.axis, f.sign)) return false;
            if (p !== undefined && !matchesParallel(candidate, p.axis)) return false;
            return true;
          });
          if (!surviving.includes(face)) continue;

          const filters = Number(on !== undefined) + Number(surface !== undefined) + Number(f !== undefined) + Number(p !== undefined);
          const narrowed = filters > 0 && surviving.length < pool.length;
          // Tie-breaker: prefer orientation/tag terms over bare `surface` alone, and nearest tags first.
          const tagRank = on === undefined ? 0 : uniqueTags.indexOf(on);
          const penalty = (surface !== undefined && f === undefined && p === undefined && on === undefined ? 2 : 0) + tagRank;

          const base: FaceQueryCandidate = {
            ...(on !== undefined ? { on } : {}),
            ...(surface !== undefined ? { surface } : {}),
            ...(f !== undefined ? { facing: f.label } : {}),
            ...(p !== undefined ? { parallel: p.label } : {}),
          };

          if (surviving.length === 1) {
            consider(base, filters, 0, narrowed, penalty);
          } else {
            const at = shortestAt(face, surviving, f?.axis);
            if (at) {
              const atAxes = Object.keys(at).length;
              consider({ ...base, at }, filters, atAxes, narrowed, penalty);
            }
          }
        }
      }
    }
  }

  return best ? formatFaceQuery(best.query) : undefined;
}
