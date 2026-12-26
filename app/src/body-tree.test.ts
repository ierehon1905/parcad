import { describe, expect, it } from "bun:test";

import { treeOf, type TreeRow } from "./body-tree";

type Body = { name: string; group?: string[] };
const said = (rows: TreeRow<Body>[]): unknown[] => rows.map((row) => ("body" in row ? row.body.name : { [row.group.name]: said(row.group.rows) }));

describe("treeOf", () => {
  it("is the bodies alone when none is in a group", () => {
    expect(said(treeOf([{ name: "base" }, { name: "lid" }]))).toEqual(["base", "lid"]);
  });

  it("nests groups in the order written", () => {
    const rows = treeOf<Body>([
      { name: "base" },
      { name: "ring", group: ["face"] },
      { name: "plate", group: ["face", "dial"] },
      { name: "numbers", group: ["face", "dial"] },
      { name: "cable" },
      { name: "glass", group: ["face"] },
    ]);
    expect(said(rows)).toEqual(["base", { face: ["ring", { dial: ["plate", "numbers"] }, "glass"] }, "cable"]);
    const face = rows[1] as { group: { bodies: Body[] } };
    expect(face.group.bodies.map((b) => b.name)).toEqual(["ring", "plate", "numbers", "glass"]);
  });
});
