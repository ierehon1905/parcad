import { describe, expect, test } from "bun:test";
import { unpackMeshed } from "./meshed";

function packMeshed(json: object, positions: number[], normals: number[], indices: number[]): Uint8Array<ArrayBuffer> {
  const text = new TextEncoder().encode(JSON.stringify(json));
  const pad = (4 - (text.length % 4)) % 4;
  const total = 16 + text.length + pad + 4 * (positions.length + normals.length + indices.length);
  const buf = new ArrayBuffer(total);
  new Uint32Array(buf, 0, 4).set([text.length, positions.length, normals.length, indices.length]);
  new Uint8Array(buf, 16, text.length).set(text);
  new Uint8Array(buf, 16 + text.length, pad).fill(0x20);
  let at = 16 + text.length + pad;
  new Float32Array(buf, at, positions.length).set(positions);
  at += 4 * positions.length;
  new Float32Array(buf, at, normals.length).set(normals);
  at += 4 * normals.length;
  new Uint32Array(buf, at, indices.length).set(indices);
  return new Uint8Array(buf);
}

describe("unpackMeshed", () => {
  test("unpacks aligned ArrayBuffer and Uint8Array without copying typed arrays", () => {
    // Pick JSON whose length is not a multiple of 4 to exercise padding.
    const meta = { positions: [], normals: [], indices: [], snapshot: { volume_mm3: 1.5 }, edges: [] };
    const packed = packMeshed(meta, [1.5, -2.25, 3.0], [0, 0, 1], [0, 1, 2]);
    const fromBuf = unpackMeshed(packed.buffer) as {
      positions: Float32Array;
      normals: Float32Array;
      indices: Uint32Array;
      snapshot: { volume_mm3: number };
    };
    expect(fromBuf.positions).toBeInstanceOf(Float32Array);
    expect(fromBuf.normals).toBeInstanceOf(Float32Array);
    expect(fromBuf.indices).toBeInstanceOf(Uint32Array);
    expect(fromBuf.positions.buffer).toBe(packed.buffer);
    expect(Array.from(fromBuf.positions)).toEqual([1.5, -2.25, 3.0]);
    expect(Array.from(fromBuf.normals)).toEqual([0, 0, 1]);
    expect(Array.from(fromBuf.indices)).toEqual([0, 1, 2]);
    expect(fromBuf.snapshot.volume_mm3).toBe(1.5);

    // Unaligned subarray view still unpacks cleanly.
    const outer = new Uint8Array(packed.byteLength + 1);
    outer.set(packed, 1);
    const unaligned = outer.subarray(1);
    const fromUnaligned = unpackMeshed(unaligned) as typeof fromBuf;
    expect(Array.from(fromUnaligned.positions)).toEqual([1.5, -2.25, 3.0]);
    expect(Array.from(fromUnaligned.indices)).toEqual([0, 1, 2]);
  });
});
