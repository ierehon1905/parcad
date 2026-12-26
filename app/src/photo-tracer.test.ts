import { expect, test } from "bun:test";
import shared from "../../eval/viewer-photo.json";
import { type PackedPhoto, unpack, whyNoCard } from "./photo-tracer";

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

test("a browser with no card to draw on is told where a photo is", () => {
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
  const why = (userAgent: string, maxTouchPoints = 0) => whyNoCard({ userAgent, maxTouchPoints });
  expect(why(`${mac} Version/27.2 Safari/605.1.15`)).toContain("Safari on macOS 26");
  expect(why(`${mac} Version/18.5 Safari/605.1.15`, 5)).toContain("iOS 26");
  expect(why("Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/140.0 Mobile/15E148 Safari/604.1")).toContain("iOS 26");
  expect(why("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36")).toContain("graphics acceleration");
  expect(why("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0")).toContain("needs Chrome");
});
