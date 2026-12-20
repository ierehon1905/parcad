import { describe, expect, test } from "bun:test";
import { box, build, cylinder, frame } from "../dsl";

describe("Core v2 selectors, FaceSelection, and open-face shell", () => {
  test("shape.faces().expect().edges() emits face-traversal selector and stamps features", () => {
    const deck = frame(0, 0, 20).tilt(12, "-y");
    const body = box(60, 40, 6).in(deck, "bottom").tag("deck");
    const doc = build(
      body
        .faces({ on: "deck", facing: deck.z })
        .expect({ count: 1 })
        .edges({ curve: "circle", role: "hole" })
        .expect({ count: 4 })
        .chamfer(0.5),
    );
    const chamfer = doc.nodes[doc.root] as Record<string, unknown>;
    expect(chamfer.op).toBe("chamfer");
    expect(chamfer.selector).toEqual({
      faces: { on: "deck", facing: deck.z },
      expectFaces: { count: 1 },
      edges: { curve: "circle", role: "hole" },
    });
    expect(chamfer.expect).toEqual({ count: 4 });
    const reqs = (doc.requires ?? []).map((r) => r.feature);
    expect(reqs).toContain("selector-v2");
    expect(reqs).toContain("face-selectors");
  });

  test("in: frame serializes orthonormal basis without leaking private outline", () => {
    const plate = box(40, 30, 6);
    const top = plate.face("+z"); // carries private `outline` on Frame
    const doc = build(
      plate.edges({ in: top, parallel: "x", at: { y: "max" }, band: { z: [-1, 5] } }).fillet(1),
    );
    const fillet = doc.nodes[doc.root] as { selector: { in: Record<string, unknown> } };
    expect(Object.keys(fillet.selector.in).sort()).toEqual(["origin", "x", "y", "z"]);
    expect("outline" in fillet.selector.in).toBe(false);
  });

  test("any (OR) edge query stamps selector-v2 and validates branches", () => {
    const part = box(20, 20, 10);
    const doc = build(
      part
        .edges({
          any: [
            { parallel: "x", at: { z: "max" } },
            { parallel: "y", at: { z: "min" } },
          ],
        })
        .fillet(1),
    );
    const reqs = (doc.requires ?? []).map((r) => r.feature);
    expect(reqs).toContain("selector-v2");
    expect(() => part.edges({ any: [] })).toThrow("any is empty");
    expect(() => part.edges({ any: [{}] })).toThrow("any[0] is empty");
  });

  test("open-face shell emits open FaceTarget and rejects foreign FaceSelection", () => {
    const a = box(40, 30, 20);
    const b = box(10, 10, 10);
    const doc = build(a.shell(2, { open: a.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }) }));
    const node = doc.nodes[doc.root] as Record<string, unknown>;
    expect(node.op).toBe("shell");
    expect(node.open).toEqual({
      selector: { facing: "+z", at: { z: "max" } },
      expect: { count: 1 },
    });
    const reqs = (doc.requires ?? []).map((r) => r.feature);
    expect(reqs).toContain("face-selectors");
    expect(reqs).toContain("shell-open-faces");

    // Plain FaceQuery also works in open:
    const plain = build(cylinder(10, 20).shell(2, { open: { facing: "top" }, corners: "sharp" }));
    expect((plain.nodes[plain.root] as Record<string, unknown>).corners).toBe("sharp");
    expect((plain.nodes[plain.root] as Record<string, unknown>).open).toEqual({ selector: { facing: "top" } });

    // FaceSelection from a different shape is refused loudly.
    expect(() => a.shell(2, { open: b.faces({ facing: "+z" }) })).toThrow("from the shape being shelled");
    // Legacy closed shell keeps zero new requires!
    const closed = build(a.shell(2));
    expect(closed.requires).toBeUndefined();
    expect((closed.nodes[closed.root] as Record<string, unknown>).open).toBeUndefined();
  });

  test("legacy v1 selector spellings keep working without stamping selector-v2", () => {
    const part = box(20, 20, 10);
    const compact = build(part.edges(">Z and |X").fillet(1));
    expect(compact.requires).toBeUndefined();

    const adj = build(part.edges({ curve: "circle", role: "hole", adjacentTo: { faceNormal: "+z" } }).chamfer(0.5));
    expect(adj.requires).toBeUndefined();

    const notQ = build(part.edges({ dihedral: "convex", not: { parallel: "z" } }).fillet(1));
    expect((notQ.requires ?? []).map((r) => r.feature)).toEqual(["query-not"]);
  });

  test("face selector validates surface kinds and rejects empty or invalid queries", () => {
    const part = box(20, 20, 10);
    expect(() => part.faces({} as never)).toThrow("face query is empty");
    expect(() => part.faces({ surface: "flat" as never })).toThrow('write "plane" instead');
    expect(() => part.faces({ kind: "plane" } as never)).toThrow('write surface: "plane" instead');
    expect(() => part.faces(part.face("+z") as never)).toThrow("takes a selector, not a frame");
  });
});
