import { expect, test } from "bun:test";
import shared from "../../../eval/viewer-mesh.json";
import { readMesh } from "./mesh";

/** Each triangle as its face and corners on a coarse grid, turned to start at its least corner. */
function triangles(positions: ArrayLike<number>, indices: ArrayLike<number>, runs: { face: number; start: number; count: number }[]) {
  const corner = (v: number) => [0, 1, 2].map((axis) => Math.round(positions[v * 3 + axis] * 100)).join(",");
  const out: string[] = [];
  for (const run of runs) {
    for (let t = run.start; t < run.start + run.count; t++) {
      const corners = [0, 1, 2].map((k) => corner(indices[t * 3 + k]));
      const least = corners.indexOf([...corners].sort()[0]);
      out.push(`${run.face}: ${[0, 1, 2].map((k) => corners[(least + k) % 3]).join(" ")}`);
    }
  }
  return out.sort();
}

test("the mesh mesh_walk.rs wrote reads back into the same triangles, faces and normals", () => {
  const { mesh, packed } = shared;
  const read = readMesh(Uint8Array.from(Buffer.from(packed, "base64")), (face) => -face);
  expect(read.faceRuns.map((run) => run.face)).toEqual([4, 1]);
  expect(triangles(read.positions, read.indices, read.faceRuns)).toEqual(triangles(mesh.positions, mesh.indices, mesh.face_runs));

  const step = 13.5 / (2 ** 14 - 1);
  const used = new Set(mesh.indices);
  expect(read.positions.length / 3).toBe(used.size);
  for (let v = 0; v < read.positions.length / 3; v++) {
    const near = [...used].find((s) => [0, 1, 2].every((axis) => Math.abs(mesh.positions[s * 3 + axis] - read.positions[v * 3 + axis]) <= step));
    if (near === undefined) throw new Error(`vertex ${v} is no vertex of the part`);
    const along = [0, 1, 2].reduce((sum, axis) => sum + mesh.normals[near * 3 + axis] * read.normals[v * 3 + axis], 0);
    expect(along).toBeGreaterThan(0.99999);
  }
});
