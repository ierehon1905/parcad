/**
 * Binary wire unpacking for `meshed` payloads from `crates/parcad-host/src/meshed.rs`:
 * four little-endian u32 lengths (JSON byte length, positions/normals/indices counts),
 * UTF-8 JSON with those arrays empty, padding to a 4-byte boundary, and raw little-endian
 * Float32/Float32/Uint32 arrays viewed directly over the buffer without copying.
 */
export function unpackMeshed(payload: ArrayBuffer | Uint8Array): unknown {
  const bytes = payload instanceof Uint8Array ? payload : new Uint8Array(payload);
  // TypedArray views require a 4-byte-aligned byteOffset; copy only when sliced unaligned.
  const aligned = bytes.byteOffset % 4 === 0;
  const buffer = aligned ? bytes.buffer : bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  const base = aligned ? bytes.byteOffset : 0;
  const [textLen, positionsLen, normalsLen, indicesLen] = new Uint32Array(buffer, base, 4);
  const json = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, base + 16, textLen))) as Record<string, unknown>;
  let at = base + 16 + Math.ceil(textLen / 4) * 4;
  json.positions = new Float32Array(buffer, at, positionsLen);
  at += 4 * positionsLen;
  json.normals = new Float32Array(buffer, at, normalsLen);
  at += 4 * normalsLen;
  json.indices = new Uint32Array(buffer, at, indicesLen);
  return json;
}

/** Several of the above, each behind its length as a u32. */
export function unpackEach(payload: ArrayBuffer): unknown[] {
  const found: unknown[] = [];
  for (let at = 0; at < payload.byteLength; ) {
    const [length] = new Uint32Array(payload, at, 1);
    found.push(unpackMeshed(new Uint8Array(payload, at + 4, length)));
    at += 4 + length;
  }
  return found;
}

/** What a request asks for to be answered this way, and what such an answer says it is. */
export const asArrays = "application/octet-stream";

/** An evaluation out of an HTTP reply, packed or not: a host older than this page answers JSON. */
export async function evaluatedFrom<T>(response: Response): Promise<T> {
  const packed = response.headers.get("content-type")?.includes(asArrays);
  return (packed ? unpackMeshed(await response.arrayBuffer()) : await response.json()) as T;
}

/** An evaluation out of the desktop window's own channel. */
export function evaluatedIn<T>(raw: unknown): T {
  return (raw instanceof ArrayBuffer || raw instanceof Uint8Array ? unpackMeshed(raw) : raw) as T;
}
