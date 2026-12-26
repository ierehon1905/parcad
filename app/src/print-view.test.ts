/** What the window's Problems says of pieces with no way up, or on an edge, and which piece a body is. */
import { describe, expect, test } from "bun:test";
import { onEdge, pieceOf, type PrintLayout } from "./print-view";

type How = "laid_flat" | "on_edge";
const laid = (...pieces: [name: string, on_edge?: How][]): PrintLayout => ({
  bed: { name: "usual", x: 256, y: 256, z: 256, stated: false },
  beds: [[0, 0, 0]],
  pieces: pieces.map(([name, on_edge]) => ({ name, bodies: name ? [name] : [], size: [1, 1, 1], pose: [], on_edge })),
});
const words = (...pieces: [name: string, on_edge?: How][]) => onEdge(laid(...pieces)).map((row) => row.words);

describe("onEdge", () => {
  test("names the pieces laid flat for want of a way up, and nothing where every one has it", () => {
    expect(onEdge(laid(["base"], ["trim", "laid_flat"], ["cap", "laid_flat"]))).toEqual([
      { words: "No way up given for trim and cap: laid on the largest flat side", bodies: ["trim", "cap"] },
    ]);
    expect(words(["base"])).toEqual([]);
    expect(words(["", "laid_flat"])).toEqual(["No way up given for the part: laid on the largest flat side"]);
  });

  test("every piece is in one line, whichever the host's findings name first", () => {
    expect(onEdge(laid(["disc", "on_edge"], ["ring", "laid_flat"], ["key0", "on_edge"]))).toEqual([
      { words: "No way up given for ring: laid on the largest flat side", bodies: ["ring"] },
      { words: "On an edge on the bed: disc and key0", bodies: ["disc", "key0"] },
    ]);
  });

  test("many pieces are counted", () => {
    const many = ["a", "b", "c", "d", "e", "f"].map((name) => [name, "laid_flat"] as [string, How]);
    expect(words(...many)).toEqual(["No way up given for a, b, c, d and 2 more: laid on the largest flat side"]);
  });
});

test("a body is found in its piece, and a part in one solid is its own", () => {
  expect(pieceOf(laid(["base"], ["lid"]), "lid")?.name).toBe("lid");
  expect(pieceOf(laid(["base"], ["lid"]), undefined)).toBeUndefined();
  expect(pieceOf(laid([""]), undefined)?.bodies).toEqual([]);
});
