import { describe, expect, it } from "bun:test";

import { bodyNameAt } from "./hidden-marks";

describe("bodyNameAt", () => {
  const source = `const lid = plate.union(lip);\nconst lidder = 1;\nreturn { base: box(1, 1, 1), lid };`;

  it("finds the declaration, not a longer name that starts the same", () => {
    expect(bodyNameAt(source, "lid")).toBe(source.indexOf("lid ="));
  });

  it("falls back to the key in the returned object", () => {
    expect(bodyNameAt(source, "base")).toBe(source.indexOf("base:"));
  });

  it("finds a key in a group, past what an earlier body is made of", () => {
    const grouped = `return {\n  base: lathe({ r: 3 }),\n  display: { ring: cylinder(3, 1), glass },\n};`;
    expect(bodyNameAt(grouped, "ring")).toBe(grouped.indexOf("ring:"));
    expect(bodyNameAt(grouped, "glass")).toBe(grouped.indexOf("glass"));
  });

  it("finds a key in quotes, and not the same name in a check", () => {
    const quoted = `return { checks: [{ clear: ["top-lid", "base"] }], base, "top-lid": shape };`;
    expect(bodyNameAt(quoted, "top-lid")).toBe(quoted.lastIndexOf("top-lid"));
  });

  it("names nothing it cannot find", () => {
    expect(bodyNameAt(source, "hinge")).toBeUndefined();
  });
});
