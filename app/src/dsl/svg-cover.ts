import { arcPoint, bezierPoint, type SvgPoint, type SvgSegment } from "./svg";

/** A filled shape as straight edges in mm, for asking what it covers: `ax, ay, bx, by` for each, as flat as the sandbox needs to be quick. */
export interface SvgRegion {
  edges: number[];
  fillRule: "nonzero" | "evenodd";
  bounds: { minX: number; maxX: number; minY: number; maxY: number };
}

export function svgRegion(polys: SvgPoint[][], fillRule: "nonzero" | "evenodd"): SvgRegion {
  const edges: number[] = [];
  const bounds = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity };
  for (const poly of polys) {
    for (let i = 0; i < poly.length; i++) {
      const from = poly[i];
      const to = poly[(i + 1) % poly.length];
      edges.push(from[0], from[1], to[0], to[1]);
      bounds.minX = Math.min(bounds.minX, from[0]);
      bounds.maxX = Math.max(bounds.maxX, from[0]);
      bounds.minY = Math.min(bounds.minY, from[1]);
      bounds.maxY = Math.max(bounds.maxY, from[1]);
    }
  }
  return { edges, fillRule, bounds };
}

/** A subpath as points through `at`, its chords within `sag` mm of its curves. */
export function svgFlattenWithin(segments: SvgSegment[], at: (x: number, y: number) => [number, number], sag: number): SvgPoint[] {
  const out: SvgPoint[] = [];
  for (const segment of segments) {
    out.push(at(segment.from[0], segment.from[1]));
    if (segment.kind === "line") continue;
    const point = (t: number): SvgPoint => {
      const [x, y] = segment.kind === "bezier" ? bezierPoint([segment.from, ...segment.controls, segment.to], t) : arcPoint(segment, segment.start + t * segment.sweep);
      return at(x, y);
    };
    const probes = Array.from({ length: 9 }, (_, k) => point(k / 8));
    // A chord over 1/8 of the curve stands off it by about an eighth of the second difference, and by the square of how finely it is cut.
    const bend = Math.max(...probes.slice(2).map((p, k) => Math.hypot(p[0] - 2 * probes[k + 1][0] + probes[k][0], p[1] - 2 * probes[k + 1][1] + probes[k][1])));
    const steps = Math.min(512, Math.max(2, Math.ceil(8 * Math.sqrt(bend / 8 / sag))));
    for (let s = 1; s < steps; s++) out.push(point(s / steps));
  }
  return out;
}

function inSvgRegion(x: number, y: number, { edges, fillRule }: SvgRegion): boolean {
  let winding = 0;
  let crossings = 0;
  for (let i = 0; i < edges.length; i += 4) {
    const ay = edges[i + 1];
    const by = edges[i + 3];
    if (ay > y === by > y) continue;
    if (x >= edges[i] + ((edges[i + 2] - edges[i]) * (y - ay)) / (by - ay)) continue;
    crossings++;
    winding += by > ay ? 1 : -1;
  }
  return fillRule === "evenodd" ? crossings % 2 === 1 : winding !== 0;
}

/** Whether a point stands more than `reach` from the region's outline. */
function clearOfSvgOutline(x: number, y: number, { edges }: SvgRegion, reach: number): boolean {
  for (let i = 0; i < edges.length; i += 4) {
    const ax = edges[i];
    const ay = edges[i + 1];
    const bx = edges[i + 2];
    const by = edges[i + 3];
    if ((ax < bx ? ax : bx) - reach > x || (ax > bx ? ax : bx) + reach < x || (ay < by ? ay : by) - reach > y || (ay > by ? ay : by) + reach < y) continue;
    const dx = bx - ax;
    const dy = by - ay;
    const along = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
    const ox = x - ax - along * dx;
    const oy = y - ay - along * dy;
    if (ox * ox + oy * oy <= reach * reach) return false;
  }
  return true;
}

/**
 * Where `region`'s outline runs against `other`: `inside` it or `outside` it
 * by more than `reach`, or `near` its outline. Asked at three points on every
 * piece `other`'s outline cuts it into, until both sides have been seen.
 */
function svgOutlineAgainst(region: SvgRegion, other: SvgRegion, reach: number): { inside: boolean; outside: boolean; near: boolean } {
  const seen = { inside: false, outside: false, near: false };
  const { edges } = region;
  const { edges: others, bounds } = other;
  for (let i = 0; i < edges.length; i += 4) {
    const ax = edges[i];
    const ay = edges[i + 1];
    const bx = edges[i + 2];
    const by = edges[i + 3];
    const minX = ax < bx ? ax : bx;
    const maxX = ax > bx ? ax : bx;
    const minY = ay < by ? ay : by;
    const maxY = ay > by ? ay : by;
    if (minX > bounds.maxX + reach || maxX < bounds.minX - reach || minY > bounds.maxY + reach || maxY < bounds.minY - reach) {
      seen.outside = true;
      if (seen.inside) return seen;
      continue;
    }
    const dx = bx - ax;
    const dy = by - ay;
    const square = dx * dx + dy * dy || 1;
    const cuts = [0, 1];
    for (let k = 0; k < others.length; k += 4) {
      const cx = others[k];
      const cy = others[k + 1];
      const ex = others[k + 2] - cx;
      const ey = others[k + 3] - cy;
      if ((ex > 0 ? cx : cx + ex) > maxX || (ex > 0 ? cx + ex : cx) < minX || (ey > 0 ? cy : cy + ey) > maxY || (ey > 0 ? cy + ey : cy) < minY) continue;
      const turn = dx * ey - dy * ex;
      const crossing = turn !== 0 ? ((cx - ax) * ey - (cy - ay) * ex) / turn : -1;
      if (crossing > 0 && crossing < 1) cuts.push(crossing);
      // A corner of the other outline on this edge, where two outlines part after running together.
      const corner = ((cx - ax) * dx + (cy - ay) * dy) / square;
      if (corner > 0 && corner < 1) cuts.push(corner);
    }
    if (cuts.length > 2) cuts.sort((p, q) => p - q);
    for (let k = 1; k < cuts.length; k++) {
      const piece = cuts[k] - cuts[k - 1];
      if (piece < 1e-9) continue;
      for (let s = 0.25; s < 1; s += 0.25) {
        const along = cuts[k - 1] + s * piece;
        const x = ax + along * dx;
        const y = ay + along * dy;
        const side = inSvgRegion(x, y, other) ? "inside" : "outside";
        if (seen[side] && seen.near) continue;
        if (clearOfSvgOutline(x, y, other, reach)) seen[side] = true;
        else seen.near = true;
        if (seen.inside && seen.outside) return seen;
      }
    }
  }
  return seen;
}

/** A point well inside the region: the middle of its widest run along a few level lines. */
function insideSvgRegion(region: SvgRegion): SvgPoint | undefined {
  const { edges, bounds } = region;
  let best: SvgPoint | undefined;
  let widest = 0;
  for (let k = 1; k < 16; k++) {
    const y = bounds.minY + ((bounds.maxY - bounds.minY) * (k + 0.137)) / 16;
    const xs: number[] = [];
    for (let i = 0; i < edges.length; i += 4) {
      if (edges[i + 1] > y !== edges[i + 3] > y) xs.push(edges[i] + ((edges[i + 2] - edges[i]) * (y - edges[i + 1])) / (edges[i + 3] - edges[i + 1]));
    }
    xs.sort((p, q) => p - q);
    for (let i = 1; i < xs.length; i++) {
      const x = (xs[i - 1] + xs[i]) / 2;
      if (xs[i] - xs[i - 1] > widest && inSvgRegion(x, y, region)) {
        widest = xs[i] - xs[i - 1];
        best = [x, y];
      }
    }
  }
  return best;
}

/** How closely two outlines are told apart, coarse first: mm of chord sag, and mm of overlap that counts as one. */
const SVG_COVER_TOLERANCES = [
  { sag: 0.02, reach: 0.08 },
  { sag: 0.0005, reach: 0.002 },
];

/**
 * Whether `later` covers none of `shape`, part of it, or the whole. Shapes
 * that only share an outline cover none: 2 µm of overlap is the least that
 * counts, under what the kernel would cut and far under what a printer lays.
 */
export function svgCovering(shape: (sag: number) => SvgRegion, later: (sag: number) => SvgRegion): "none" | "part" | "whole" {
  let found: "none" | "part" | "whole" = "none";
  for (const { sag, reach } of SVG_COVER_TOLERANCES) {
    const a = shape(sag);
    const b = later(sag);
    const ofA = svgOutlineAgainst(a, b, reach);
    if (ofA.inside && ofA.outside) return "part";
    const ofB = svgOutlineAgainst(b, a, reach);
    if (ofB.inside) return "part";
    const held = (region: SvgRegion, holder: SvgRegion) => {
      const middle = insideSvgRegion(region);
      return middle !== undefined && inSvgRegion(middle[0], middle[1], holder) && clearOfSvgOutline(middle[0], middle[1], holder, reach);
    };
    const overlaps = ofA.inside || held(a, b) || held(b, a);
    found = !overlaps ? "none" : ofA.outside ? "part" : "whole";
    // Settled unless the two outlines run closer together than this pass can tell.
    if (found === "part" || (found === "none" && !ofA.near && !ofB.near)) return found;
  }
  return found;
}
