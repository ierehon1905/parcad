import { expect, test } from "bun:test";
import shared from "../../../eval/viewer-photo.json";
import { type PackedPhoto, unpack, whole } from "./photo";

const { buffers } = unpack(shared.packed as unknown as PackedPhoto);
const floats = buffers.map((bytes) => new Float32Array(bytes.slice().buffer));
const [boxes, triangles, normals, materials, quads, sky, tables] = floats as [Float32Array, Float32Array, Float32Array, Float32Array, Float32Array, Float32Array, Float32Array];
const words = new Uint32Array(buffers[0]!.slice().buffer);

test("the triangles wire.rs wrote unpack into the same corners, normals, materials and flats", () => {
  const { step } = shared.packed.layout;
  expect(triangles.length).toBe(12 * shared.triangles.length);
  for (const [t, was] of shared.triangles.entries()) {
    const is = triangles.subarray(12 * t, 12 * t + 12);
    for (const place of [0, 1, 2, 4, 5, 6, 8, 9, 10]) expect(Math.abs(is[place]! - was[place]!)).toBeLessThan(2 * step);
    expect([is[3], is[7]]).toEqual([was[3], was[7]]);
    for (const corner of [0, 3, 6]) {
      const along = [0, 1, 2].reduce((sum, axis) => sum + normals[9 * t + corner + axis]! * shared.normals[t]![corner + axis]!, 0);
      expect(along).toBeGreaterThan(0.999999);
    }
  }
});

test("every triangle is in one leaf, inside every box above it", () => {
  const seen = new Array(shared.triangles.length).fill(0);
  const within = (node: number, outer: number[]) => {
    const box = [...boxes.subarray(8 * node, 8 * node + 3), ...boxes.subarray(8 * node + 4, 8 * node + 7)];
    for (const axis of [0, 1, 2]) {
      expect(box[axis]).toBeGreaterThanOrEqual(outer[axis]!);
      expect(box[3 + axis]).toBeLessThanOrEqual(outer[3 + axis]!);
    }
    const [first, count] = [words[8 * node + 3]!, words[8 * node + 7]!];
    if (count === 0) for (const child of [first, first + 1]) within(child, box);
    for (let t = first; t < first + count; t++) {
      seen[t]++;
      for (const side of [undefined, 4, 8]) {
        for (const axis of [0, 1, 2]) {
          const place = Math.fround(triangles[12 * t + axis]! + (side === undefined ? 0 : triangles[12 * t + side + axis]!));
          expect(place).toBeGreaterThan(box[axis]! - 1e-5);
          expect(place).toBeLessThan(box[3 + axis]! + 1e-5);
        }
      }
    }
  };
  within(0, [-Infinity, -Infinity, -Infinity, Infinity, Infinity, Infinity]);
  expect(seen.every((times) => times === 1)).toBe(true);
});

test("the lights and materials come through whole, the sky and the distances to one in four thousand", () => {
  const same = (is: Float32Array, was: number[]) => expect([...is]).toEqual([...new Float32Array(was)]);
  same(materials, shared.materials);
  same(quads, shared.quads);
  same(tables.subarray(0, 14), shared.tables.slice(0, 14));
  for (const [is, was] of [[sky, shared.sky], [tables, shared.tables]] as const) {
    expect(is.length).toBe(was.length);
    for (const [i, value] of was.entries()) expect(Math.abs(is[i]! - value)).toBeLessThanOrEqual(Math.abs(value) / 4096);
  }
});

test("a photo sent in pieces is the photo sent in one", async () => {
  const sent = shared.packed as unknown as PackedPhoto;
  const [third, scene] = [Math.ceil(sent.scene.length / 3), sent.scene];
  const asked: number[] = [];
  const first = { ...sent, scene: scene.slice(0, third), rest: { of: "abc", pieces: 3 } };
  const joined = await whole(first, async (of, at) => {
    expect(of).toBe("abc");
    asked.push(at);
    return scene.slice(at * third, (at + 1) * third);
  });
  expect(asked).toEqual([1, 2]);
  expect(joined.scene).toBe(scene);
  expect(await whole(sent, () => Promise.reject(new Error("nothing more to ask for")))).toBe(sent);
});
