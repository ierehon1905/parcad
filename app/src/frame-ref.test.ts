import { describe, expect, test } from "bun:test";
import { box, build, cylinder, frame, repeat, union } from "./dsl";

const requiredFeatures = (doc: ReturnType<typeof build>) => (doc.requires ?? []).map((r) => r.feature);

describe("Phase 3: kernel-resolved FrameRef and Op::Place", () => {
  test("plain numeric placements stay numeric and do not stamp frame-ref", () => {
    const base = box(40, 30, 6).in(frame(), "bottom");
    const post = cylinder(5, 10).in(base.face("+z"), "bottom");
    const doc = build(base.union(post));
    expect(requiredFeatures(doc)).not.toContain("frame-ref");
    expect(doc.nodes.some((n) => n.op === "place")).toBe(false);
  });

  test("FaceSelection.frame() emits OfFace and deduplicates shared shape nodes", () => {
    const pocket = box(40, 30, 12).cut(box(24, 16, 6).at(0, 0, 5).tag("pocket"));
    const floor = pocket.faces({ on: "pocket", facing: "+z" }).expect({ count: 1 }).frame();
    const boss = cylinder(4, 5).in(floor, "bottom");
    const doc = build(pocket.union(boss));

    expect(requiredFeatures(doc)).toContain("frame-ref");
    const placeIdx = doc.nodes.findIndex((n) => n.op === "place");
    expect(placeIdx).toBeGreaterThan(0);
    const place = doc.nodes[placeIdx] as Record<string, unknown>;
    const target = place.target as Record<string, unknown>;
    expect(target.kind).toBe("of_face");
    expect(target.selector).toEqual({ on: "pocket", facing: "+z" });
    expect(target.expect).toEqual({ count: 1 });
    expect(place.anchor).toEqual({ kind: "box_sides", x: "origin", y: "origin", z: "min" });
    // The union references the exact same pocket node ID that OfFace referenced.
    const root = doc.nodes[doc.root] as { op: string; children: number[] };
    expect(root.op).toBe("union");
    expect(root.children[0]).toBe(target.shape as number);
    expect((target.shape as number) < placeIdx).toBe(true);
  });

  test("FaceSelection.frame() refuses expectations that forbid 1 face", () => {
    const b = box(20, 20, 10);
    expect(() => b.faces({ facing: "+z" }).expect({ count: 2 }).frame()).toThrow(/resolves a single face/);
    expect(() => b.faces({ facing: "+z" }).expect({ atLeast: 2 }).frame()).toThrow(/resolves a single face/);
    expect(() => b.faces({ facing: "+z" }).expect({ count: 1 }).frame()).not.toThrow();
    expect(() => b.faces({ facing: "+z" }).expect({ atMost: 1 }).frame()).not.toThrow();
  });

  test("synchronous coordinate reads on symbolic frames throw an actionable refusal", () => {
    const u = union(box(20, 20, 6), box(10, 10, 12));
    const top = u.face("+z");
    expect(() => top.origin).toThrow(/resolved in the kernel/);
    expect(() => top.x).toThrow(/resolved in the kernel/);
    expect(() => top.y).toThrow(/resolved in the kernel/);
    expect(() => top.z).toThrow(/resolved in the kernel/);
    expect(() => top.toLocal([0, 0, 0])).toThrow(/resolved in the kernel/);
    expect(() => top.toWorld([0, 0, 0])).toThrow(/resolved in the kernel/);
    expect(() => frame().toLocal(top)).toThrow(/resolved in the kernel/);
  });

  test("chainable transforms (.at, .edge, .tilt, .turn, .flip, .over, .facing, .reach) serialize symbolically", () => {
    const part = union(box(40, 30, 8), box(10, 10, 16).at(0, 0, 4));
    const f = part
      .face("+z")
      .edge("-y")
      .at(5, 2, 0)
      .over([1, 2, 3])
      .turn(45)
      .flip()
      .reach("y", { z: 12 })
      .tilt(15, "+y")
      .facing("+x");

    const doc = build(box(4, 4, 4).in(f));
    const place = doc.nodes[doc.root] as { op: string; target: Record<string, unknown> };
    expect(place.op).toBe("place");
    expect(place.target.kind).toBe("transform");
    expect(place.target.facing).toBe("+x");

    // Face provenance for .edge(): preserved through at/turn/flip/over/reach, cleared by tilt/facing/anchor.
    expect(() => part.face("+z").at(2, 0).turn(30).flip().over([0, 0, 0]).edge("+x")).not.toThrow();
    expect(() => part.face("+z").tilt(10, "+y").edge("+x")).toThrow(/edge slides along the face/);
    expect(() => part.face("+z").facing("+x").edge("+x")).toThrow(/edge slides along the face/);
    expect(() => part.face("+z").edge("+z" as never)).toThrow(/edge takes one of the frame's own sides/);
  });

  test("frame.over() accepts another Frame both numerically and symbolically", () => {
    // Numeric + numeric stays numeric (no frame-ref stamped).
    const floor = frame(0, 0, 2);
    const usb = box(10, 8, 4).at(12, -5, 10).face("-y");
    const projected = floor.over(usb);
    expect(projected.origin).toEqual([12, -9, 2]);
    expect(requiredFeatures(build(box(2, 2, 2).in(projected)))).not.toContain("frame-ref");

    // Numeric floor over symbolic anchor emits OverTarget::Frame.
    const housing = box(40, 30, 10).cut(box(24, 16, 6).at(0, 0, 4).tag("pocket"));
    const pocketFloor = housing.faces({ on: "pocket", facing: "+z" }).frame();
    const pcb = box(20, 12, 1.6).in(frame(), "bottom");
    pcb.anchor("usb", pcb.face("-y"));
    const mountedPcb = pcb.in(pocketFloor, "bottom");

    const symOver = floor.over(mountedPcb.anchor("usb"));
    expect(() => symOver.origin).toThrow(/resolved in the kernel/);
    const doc = build(cylinder(2, 6).in(symOver, "bottom"));
    expect(requiredFeatures(doc)).toContain("frame-ref");
    const place = doc.nodes[doc.root] as { target: { kind: string; base: { kind: string }; over: { kind: string; name: string } } };
    expect(place.target.kind).toBe("transform");
    expect(place.target.base.kind).toBe("world");
    expect(place.target.over.kind).toBe("anchor");
    expect(place.target.over.name).toBe("usb");

    // Symbolic floor over numeric frame also emits OverTarget::Frame.
    const doc2 = build(cylinder(2, 6).in(pocketFloor.over(usb), "bottom"));
    const place2 = doc2.nodes[doc2.root] as { target: { kind: string; base: { kind: string }; over: { kind: string } } };
    expect(place2.target.base.kind).toBe("of_face");
    expect(place2.target.over.kind).toBe("world");

    // LocalFrame is rejected cleanly.
    expect(() => floor.over(frame().toLocal(usb) as never)).toThrow(/LocalFrame/);
  });

  test("post-boolean anchors emit DefineAnchor without self-cycles and propagate through carrying ops", () => {
    const housing = box(40, 30, 10).cut(box(24, 16, 6).at(0, 0, 4).tag("pocket"));
    housing.anchor("floor", housing.faces({ on: "pocket", facing: "+z" }).frame());
    housing.anchor("offset", housing.anchor("floor").at(5, 0));

    const shifted = housing.at(10, 0, 0).fillet(0.5, { dihedral: "convex", at: { z: "min" } });
    const post = cylinder(3, 5).in(shifted.anchor("offset"), "bottom");
    const doc = build(shifted.union(post));

    expect(requiredFeatures(doc)).toContain("frame-ref");
    const defs = doc.nodes
      .map((n, idx) => ({ idx, n }))
      .filter(({ n }) => n.op === "define_anchor");
    expect(defs.length).toBe(2);
    expect(defs[0].n.name).toBe("floor");
    expect(defs[1].n.name).toBe("offset");
    // Ensure topological order: every referenced node ID is strictly less than the referencing node ID.
    expect((defs[0].n.child as number) < defs[0].idx).toBe(true);
    expect(((defs[0].n.frame as { shape: number }).shape) < defs[0].idx).toBe(true);
    expect(defs[1].n.child).toBe(defs[0].idx);
    expect(((defs[1].n.frame as { base: { shape: number } }).base.shape)).toBe(defs[0].idx);

    // Dropping op refuses cleanly naming the dropping op.
    expect(() => housing.offset(1).anchor("floor")).toThrow(/offset carries no anchors/);

    // Duplicate declaration on the same shape is refused.
    expect(() => housing.anchor("floor", frame())).toThrow(/already declares "floor"/);
  });

  test("mate(), Shape.frame(), and repeat() work with symbolic frames and kernel anchors", () => {
    const base = box(40, 30, 10).cut(box(24, 16, 6).at(0, 0, 4).tag("pocket"));
    base.anchor("mount", base.faces({ on: "pocket", facing: "+z" }).frame());

    const plug = box(10, 10, 4).in(frame(), "bottom");
    plug.anchor("mount", plug.face("-z"));

    const seated = plug.mate(base, "mount");
    const cap = cylinder(2, 4).in(seated.frame(), "bottom");
    const doc = build({ base, plug: seated.union(cap) });

    expect(requiredFeatures(doc)).toContain("frame-ref");
    expect(doc.nodes.some((n) => n.op === "place" && (n.anchor as { kind: string }).kind === "mate_frame")).toBe(true);
    expect(doc.nodes.some((n) => n.op === "place" && (n.target as { kind: string }).kind === "shape_frame")).toBe(true);

    // repeat() numbers kernel anchors cleanly.
    const row = repeat(base, [[0, 0, 0], [50, 0, 0]]);
    expect(() => row.anchor("mount-0")).not.toThrow();
    expect(() => row.anchor("mount-1")).not.toThrow();
    const rowDoc = build(row.union(cylinder(2, 5).in(row.anchor("mount-1"), "bottom")));
    expect(requiredFeatures(rowDoc)).toContain("frame-ref");
  });

  test("symbolic frames work inside selector in: and motion checks, refused in mechanism", () => {
    const housing = box(40, 30, 10).cut(box(24, 16, 6).at(0, 0, 4).tag("pocket"));
    const floor = housing.faces({ on: "pocket", facing: "+z" }).frame();

    const filleted = housing.edges({ in: floor, at: { z: "min" } }).fillet(0.5);
    const fDoc = build(filleted);
    expect(requiredFeatures(fDoc)).toContain("frame-ref");
    const filletNode = fDoc.nodes[fDoc.root] as { selector: { in: { kind: string; shape: number } } };
    expect(filletNode.selector.in.kind).toBe("of_face");
    expect(typeof filletNode.selector.in.shape).toBe("number");

    const lid = box(20, 12, 2).in(floor.at(0, 0, 2), "bottom");
    const cDoc = build({
      housing,
      lid,
      checks: [
        { slides: { body: "lid", along: floor, mm: [0, 10] }, clearOf: ["housing"], atLeast: 0.2 },
        { turns: { body: "lid", about: floor.edge("-y"), degrees: [0, 45] }, clearOf: ["housing"], atLeast: 0.2 },
      ],
    });
    expect(requiredFeatures(cDoc)).toContain("frame-ref");
    expect((cDoc.checks![0].slides as unknown as { frame: { kind: string } }).frame.kind).toBe("of_face");
    expect((cDoc.checks![1].turns as unknown as { frame: { kind: string } }).frame.kind).toBe("transform");

    expect(() =>
      build({
        housing,
        lid,
        mechanism: { lid: { slides: { along: floor, mm: [0, 10] } } },
      }),
    ).toThrow(/mechanism joints need a concrete numeric frame/);
  });
});
