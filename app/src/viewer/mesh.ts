/**
 * Reads what `crates/parcad-host/src/mesh_walk.rs` writes: the mesh, a walk
 * over the triangles of each kernel face, repeated here, and the edges on the
 * same grid. That file says how it works.
 */

import type { FaceRun } from "../viewport";

/** What the walk met across an open edge; `Step` in mesh_walk.rs. */
const CLOSED = 0;
const NEW = 1;
const PREVIOUS = 2;
const NEXT = 3;
const SPLIT = 4;

const POSITION_BITS = 14;
const NORMAL_BITS = 10;

/** The grid every point was rounded to: where it starts, and its step in mm. */
export interface Grid {
  low: number[];
  step: number;
}

export interface Mesh {
  grid: Grid;
  positions: Float32Array;
  normals: Float32Array;
  indices: Uint32Array;
  /** In runs by face, and the faces in runs by `rank`, so each body's triangles are one span. */
  faceRuns: FaceRun[];
}

/** `rank` orders the faces: the body each is on. */
export function readMesh(bytes: Uint8Array, rank: (face: number) => number): Mesh {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const vertexCount = view.getUint32(0, true);
  const faceCount = view.getUint32(4, true);
  const stepCount = view.getUint32(8, true);
  const linkCount = view.getUint32(12, true);
  const low = [view.getFloat32(16, true), view.getFloat32(20, true), view.getFloat32(24, true)];
  const grid = view.getFloat32(28, true);
  let at = 32;

  const written: FaceRun[] = [];
  let triangleCount = 0;
  for (let i = 0; i < faceCount; i++) {
    const count = view.getUint32(at + 4, true);
    written.push({ face: view.getUint32(at, true), start: triangleCount, count });
    triangleCount += count;
    at += 8;
  }
  /** `count` numbers written as all their lowest bytes, then all the next. */
  const numbers = (count: number, byteCount: number): Uint32Array => {
    const values = new Uint32Array(count);
    for (let byte = 0; byte < byteCount; byte++) {
      for (let i = 0; i < count; i++) values[i] |= bytes[at + i] << (8 * byte);
      at += count;
    }
    return values;
  };
  const residues = [0, 1, 2, 3, 4].map(() => numbers(vertexCount, 2));
  const steps = bytes.subarray(at, at + stepCount);
  at += stepCount;
  const links = numbers(linkCount, 3);

  // Three grid coordinates and two of the unfolded normal for each vertex.
  const placed = residues.map(() => new Int32Array(vertexCount));
  const masks = [POSITION_BITS, POSITION_BITS, POSITION_BITS, NORMAL_BITS, NORMAL_BITS].map((bits) => (1 << bits) - 1);
  let vertices = 0;
  let stepAt = 0;
  let linkAt = 0;
  /** The next vertex, near where the triangle behind edge a-b would be mirrored to. */
  const newVertex = (a: number, b: number, behind: number): number => {
    for (let axis = 0; axis < 5; axis++) {
      const values = placed[axis];
      const expected = a < 0 ? 0 : values[a] + values[b] - values[behind];
      const residue = residues[axis][vertices];
      values[vertices] = (expected + ((residue >>> 1) ^ -(residue & 1))) & masks[axis];
    }
    return vertices++;
  };
  const knownVertex = () => vertices - links[linkAt++];

  const walked = new Uint32Array(triangleCount * 3);
  let corner = 0;
  const triangle = (a: number, b: number, c: number) => {
    walked[corner++] = a;
    walked[corner++] = b;
    walked[corner++] = c;
  };

  // The open edges: from, to, and the third vertex of the triangle written on them.
  const open = new Int32Array((triangleCount + 4) * 3);
  let top = 0;
  const push = (from: number, to: number, behind: number) => {
    open[top * 3] = from;
    open[top * 3 + 1] = to;
    open[top * 3 + 2] = behind;
    top++;
  };
  /** Where each loop starts in `open`, and where it started before its first edges closed. */
  const loops: { first: number; floor: number }[] = [];

  const spread = () => {
    while (loops.length > 0) {
      const loop = loops[loops.length - 1];
      if (top === loop.first) {
        loops.pop();
        top = loop.floor;
        continue;
      }
      top--;
      const a = open[top * 3];
      const b = open[top * 3 + 1];
      const behind = open[top * 3 + 2];
      const step = steps[stepAt++];
      if (step === CLOSED) continue;
      let w: number;
      if (step === PREVIOUS) {
        top--;
        w = open[top * 3];
        const last = (top - 1) * 3;
        if (top === loop.first + 1 && open[last] === b && open[last + 1] === w) top--;
        else push(w, b, a);
      } else if (step === NEXT) {
        w = open[loop.first * 3 + 1];
        loop.first++;
        push(a, w, b);
      } else if (step === SPLIT) {
        const split = top - 1 - links[linkAt++];
        w = open[split * 3];
        open.copyWithin((split + 1) * 3, split * 3, top * 3);
        open[split * 3 + 1] = b;
        open[split * 3 + 2] = a;
        top++;
        push(a, w, b);
        loops.push({ first: split + 1, floor: split + 1 });
      } else {
        w = step === NEW ? newVertex(a, b, behind) : knownVertex();
        push(a, w, b);
        push(w, b, a);
      }
      triangle(b, a, w);
    }
  };

  for (const run of written) {
    const end = (run.start + run.count) * 3;
    while (corner < end) {
      let before = -1;
      const seedVertex = () => (before = steps[stepAt++] === NEW ? newVertex(before, before, before) : knownVertex());
      const a = seedVertex();
      const b = seedVertex();
      const c = seedVertex();
      triangle(a, b, c);
      top = 0;
      push(a, b, c);
      push(b, c, a);
      push(c, a, b);
      loops.push({ first: 0, floor: 0 });
      spread();
    }
  }

  const positions = new Float32Array(vertexCount * 3);
  const normals = new Float32Array(vertexCount * 3);
  const half = (1 << (NORMAL_BITS - 1)) - 1;
  for (let v = 0; v < vertexCount; v++) {
    for (let axis = 0; axis < 3; axis++) positions[v * 3 + axis] = low[axis] + placed[axis][v] * grid;
    let x = placed[3][v] / half - 1;
    let y = placed[4][v] / half - 1;
    const z = 1 - Math.abs(x) - Math.abs(y);
    if (z < 0) {
      const folded = x;
      x = (1 - Math.abs(y)) * (x < 0 ? -1 : 1);
      y = (1 - Math.abs(folded)) * (y < 0 ? -1 : 1);
    }
    const length = Math.hypot(x, y, z) || 1;
    normals[v * 3] = x / length;
    normals[v * 3 + 1] = y / length;
    normals[v * 3 + 2] = z / length;
  }

  const indices = new Uint32Array(triangleCount * 3);
  const faceRuns: FaceRun[] = [];
  let start = 0;
  for (const run of [...written].sort((a, b) => rank(a.face) - rank(b.face) || a.face - b.face)) {
    indices.set(walked.subarray(run.start * 3, (run.start + run.count) * 3), start * 3);
    faceRuns.push({ face: run.face, start, count: run.count });
    start += run.count;
  }
  return { grid: { low, step: grid }, positions, normals, indices, faceRuns };
}

/** Every edge's points, in the order its edges were sent. */
export function readLines(bytes: Uint8Array, { low, step }: Grid): [number, number, number][][] {
  const edgeCount = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, true);
  let at = 4;
  /** The next `count` numbers, each three bytes wide: all their lowest bytes, then the next. */
  const numbers = (count: number) => {
    const values = new Uint32Array(count);
    for (let i = 0; i < count; i++) values[i] = bytes[at + i]! | (bytes[at + count + i]! << 8) | (bytes[at + 2 * count + i]! << 16);
    at += 3 * count;
    return values;
  };
  const counts = numbers(edgeCount);
  const pointCount = counts.reduce((sum, count) => sum + count, 0);
  const residues = [0, 1, 2].map(() => numbers(pointCount));
  const edges: [number, number, number][][] = [];
  const last = [0, 0, 0];
  const before = [0, 0, 0];
  let point = 0;
  for (const count of counts) {
    const points: [number, number, number][] = [];
    for (let i = 0; i < count; i++, point++) {
      for (let axis = 0; axis < 3; axis++) {
        const residue = residues[axis]![point]!;
        const expected = i === 0 ? last[axis]! : 2 * last[axis]! - before[axis]!;
        const placed = expected + ((residue >>> 1) ^ -(residue & 1));
        before[axis] = i === 0 ? placed : last[axis]!;
        last[axis] = placed;
      }
      points.push([low[0]! + last[0]! * step, low[1]! + last[1]! * step, low[2]! + last[2]! * step]);
    }
    edges.push(points);
  }
  return edges;
}
