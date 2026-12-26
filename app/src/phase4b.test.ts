import { describe, expect, test } from "bun:test";
import { box, build, cylinder, frame, group, union } from "./dsl";

describe("Phase 4B: Frame.toward and Frame.awayFrom", () => {
  test("numeric toward/awayFrom match canonical faceFrame convention and custom up", () => {
    const a = frame(0, 0, 0);
    const f = a.toward([0, 30, 40]);
    expect(f.origin).toEqual([0, 0, 0]);
    expect(f.z[0]).toBeCloseTo(0, 9);
    expect(f.z[1]).toBeCloseTo(0.6, 9);
    expect(f.z[2]).toBeCloseTo(0.8, 9);
    // Default up is +Z -> x = normalize([0,0,1] x [0,0.6,0.8]) = [-1,0,0]
    expect(f.x[0]).toBeCloseTo(-1, 9);
    expect(f.x[1]).toBeCloseTo(0, 9);
    expect(f.x[2]).toBeCloseTo(0, 9);
    // y = z x x = [0, -0.8, 0.6]
    expect(f.y[1]).toBeCloseTo(-0.8, 9);
    expect(f.y[2]).toBeCloseTo(0.6, 9);

    const away = frame(10, 0, 0).awayFrom([0, 0, 0]);
    expect(away.origin).toEqual([10, 0, 0]);
    expect(away.z).toEqual([1, 0, 0]);
    expect(away.x).toEqual([0, 1, 0]);
    expect(away.y).toEqual([0, 0, 1]);

    // Aiming straight up with custom up locks roll along +Y -> x = +X, y = +Y.
    const upLocked = frame(0, 0, 0).toward([0, 0, 20], { up: "+y" });
    expect(upLocked.z).toEqual([0, 0, 1]);
    expect(upLocked.x).toEqual([1, 0, 0]);
    expect(upLocked.y).toEqual([0, 1, 0]);

    // Eager numeric aiming does NOT stamp frame-ref or frame-aim.
    const doc = build(cylinder(2, 10).in(f, "bottom"));
    expect(doc.requires).toBeUndefined();
  });

  test("symbolic toward/awayFrom emit FrameRef aim and stamp frame-ref + frame-aim", () => {
    const a = box(10, 10, 10).cut(cylinder(2, 12));
    const b = box(10, 10, 10).at(20, 0, 10);
    const aimed = a.faces({ facing: "+z" }).frame().toward(b.face("+z"), { up: "+y" });
    const doc = build(a.union(cylinder(2, 20).in(aimed, "bottom")));
    const features = (doc.requires ?? []).map((r) => r.feature);
    expect(features).toContain("frame-ref");
    expect(features).toContain("frame-aim");

    const place = doc.nodes.find((n) => n.op === "place") as { target: { kind: string; aim?: Record<string, unknown> } };
    expect(place.target.kind).toBe("transform");
    expect(place.target.aim).toBeDefined();
    expect(place.target.aim?.up).toBe("+y");
    expect(place.target.aim?.away).toBeUndefined();

    const awayDoc = build(a.union(cylinder(2, 10).in(a.faces({ facing: "+z" }).frame().awayFrom([0, 0, 0]), "bottom")));
    const awayPlace = awayDoc.nodes.find((n) => n.op === "place") as { target: { aim?: { away?: boolean } } };
    expect(awayPlace.target.aim?.away).toBe(true);
  });

  test("refuses zero distance, parallel up, zero up, LocalFrame, and unknown options", () => {
    const o = frame(5, 5, 5);
    expect(() => o.toward([5, 5, 5])).toThrow(/coincides/i);
    expect(() => o.awayFrom(frame(5, 5, 5))).toThrow(/coincides/i);
    expect(() => o.toward([5, 5, 25], { up: "+z" })).toThrow(/parallel/i);
    expect(() => o.toward([5, 5, 25], { up: [0, 0, 0] })).toThrow(/zero length/i);
    expect(() => o.toward(o.toLocal(frame(10, 0, 0)) as unknown as [number, number, number])).toThrow(/LocalFrame/i);
    expect(() => o.toward([10, 0, 0], { roll: 15 } as unknown as { up?: "+z" })).toThrow(/no key "roll"/i);
  });
});

describe("Phase 4B: Shape.mate and Group.mate options ({ gap, turn, flush })", () => {
  test("numeric mate options stay eager and do not stamp mate-options", () => {
    const base = box(40, 30, 10).in(frame(), "bottom");
    const lid0 = box(40, 20, 4);
    const lid = lid0.mate(lid0.face("-z"), base.face("+z"), { gap: 0.5, turn: 90 });
    const btn0 = box(10, 6, 4);
    const btn = btn0.mate(btn0.face("+z"), base.face("+z"), { flush: true, gap: 1 });
    // Lid bottom sits at z = 10.5 (so lid center at z = 12.5); rotated 90 deg around Z.
    expect(lid.frame().origin[2]).toBeCloseTo(12.5, 9);
    // Button top sits at z = 11.0 (flush with base top 10 + gap 1, so center at z = 9.0).
    expect(btn.frame().origin[2]).toBeCloseTo(9.0, 9);
    expect(btn.frame().z).toEqual([0, 0, 1]);

    const doc = build({ base, lid, btn });
    const features = (doc.requires ?? []).map((r) => r.feature);
    expect(features).not.toContain("mate-options");
  });

  test("symbolic mate and group.mate stamp mate-options ONLY for non-default options", () => {
    const base = box(40, 30, 10).cut(cylinder(2, 12));
    const cap = box(20, 10, 4);
    const plain = cap.mate(cap.face("-z"), base.faces({ facing: "+z" }).frame());
    const plainDoc = build({ base, cap: plain });
    expect((plainDoc.requires ?? []).map((r) => r.feature)).not.toContain("mate-options");

    const withOpts = cap.mate(cap.face("+z"), base.faces({ facing: "+z" }).frame(), { gap: 0.5, turn: 90, flush: true });
    const optsDoc = build({ base, cap: withOpts });
    expect((optsDoc.requires ?? []).map((r) => r.feature)).toContain("mate-options");
    const place = optsDoc.nodes.find((n) => n.op === "place") as { anchor: Record<string, unknown> };
    expect(place.anchor.gap).toBe(0.5);
    expect(place.anchor.turn).toBe(90);
    expect(place.anchor.flush).toBe(true);

    // Group.mate with shared anchor name + options
    const a = box(10, 10, 4).anchor("mount", frame(0, 0, 2));
    const b = box(6, 6, 2).at(0, 0, -2);
    const g = group({ a, b });
    const target = box(30, 30, 4).anchor("mount", frame(0, 0, 2));
    const matedGroup = g.mate(target, "mount", { gap: 1.5, flush: true });
    const gDoc = build({ target, g: matedGroup });
    expect((gDoc.requires ?? []).map((r) => r.feature)).toContain("mate-options");
  });

  test("refuses invalid mate options clearly", () => {
    const a = box(10, 10, 10);
    const b = box(10, 10, 10);
    expect(() => a.mate(a.face("-z"), b.face("+z"), { offset: 1 } as unknown as { gap?: number })).toThrow(/no key "offset"/i);
    expect(() => a.mate(a.face("-z"), b.face("+z"), { gap: Number.NaN })).toThrow(/finite distance/i);
    expect(() => a.mate(a.face("-z"), b.face("+z"), { flush: "yes" as unknown as boolean })).toThrow(/true or false/i);
  });
});

describe("Phase 4B: Shape.piece(query) (Op::SelectBody)", () => {
  test("emits Op::SelectBody and stamps select-body (and frame-ref only when symbolic)", () => {
    const gate = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22));
    const [under] = gate.splitAt(20);
    const right = under.piece({ at: "+x" });
    const doc = build(right);
    const features = (doc.requires ?? []).map((r) => r.feature);
    expect(features).toContain("select-body");
    expect(features).not.toContain("frame-ref");
    expect(doc.nodes[doc.root].op).toBe("select_body");

    // Symbolic `in` frame stamps both select-body and frame-ref.
    const refShape = box(20, 20, 4).cut(cylinder(2, 6));
    const symPiece = under.piece({ at: "+x", in: refShape.faces({ facing: "+z" }).frame() });
    const symDoc = build(symPiece);
    const symFeatures = (symDoc.requires ?? []).map((r) => r.feature);
    expect(symFeatures).toContain("select-body");
    expect(symFeatures).toContain("frame-ref");

    // Legacy pieces(2) still works and does NOT stamp select-body.
    const [l, r] = under.pieces(2);
    const legacyDoc = build({ l, r });
    expect((legacyDoc.requires ?? []).map((f) => f.feature)).not.toContain("select-body");
  });

  test("validates piece query and refuses Group.piece", () => {
    const s = box(10, 10, 10);
    expect(() => s.piece({})).toThrow(/empty/i);
    expect(() => s.piece({ in: frame() })).toThrow(/empty/i);
    expect(() => s.piece({ index: 0 } as unknown as { at?: "+x" })).toThrow(/no key "index"/i);
    expect(() => s.piece({ size: "medium" as unknown as "largest" })).toThrow(/largest.*smallest/i);
    expect(() => s.piece({ nearest: [1, 2] as unknown as [number, number, number] })).toThrow(/three finite/i);

    const g = group({ a: box(10, 10, 10), b: box(5, 5, 5).at(20, 0, 0) });
    expect(() => (g as unknown as { piece(q: unknown): unknown }).piece({ at: "+x" })).toThrow(/a, b.*piece-selected/i);
  });
});
