/** What the window's Problems says of pieces with no way up, or on an edge. */
import { describe, expect, test } from "bun:test";
import { onEdgeWords, type PrintLayout } from "./print-view";

type How = "laid_flat" | "on_edge";
const laid = (...pieces: [name: string, on_edge?: How][]): PrintLayout => ({
  bed: { name: "usual", x: 256, y: 256, z: 256, stated: false },
  beds: [[0, 0, 0]],
  pieces: pieces.map(([name, on_edge]) => ({ name, bodies: name ? [name] : [], size: [1, 1, 1], pose: [], on_edge })),
});

describe("onEdgeWords", () => {
  test("names the pieces laid flat for want of a way up, and nothing where every one has it", () => {
    expect(onEdgeWords(laid(["base"], ["trim", "laid_flat"], ["cap", "laid_flat"]), "laid_flat")).toBe("No way up given for trim and cap: laid on the largest flat side");
    expect(onEdgeWords(laid(["base"], ["trim", "laid_flat"]), "on_edge")).toBeUndefined();
    expect(onEdgeWords(laid(["", "laid_flat"]), "laid_flat")).toBe("No way up given for the part: laid on the largest flat side");
  });

  test("a piece on an edge is said as one, and many pieces are counted", () => {
    expect(onEdgeWords(laid(["key0", "on_edge"]), "on_edge")).toBe("On an edge on the bed: key0");
    const many = laid(...["a", "b", "c", "d", "e", "f"].map((name) => [name, "laid_flat"] as [string, How]));
    expect(onEdgeWords(many, "laid_flat")).toBe("No way up given for a, b, c, d and 2 more: laid on the largest flat side");
  });
});
