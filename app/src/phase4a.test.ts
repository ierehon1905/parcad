import { describe, expect, test } from "bun:test";
import * as dsl from "./dsl";
import { __parcadReadPartsWith, box, build, cylinder, extrude, frame, group, importPart, intersect, printedTogether, sheet, union } from "./dsl";

const rect = (w: number, h: number, cx = 0, cy = 0): dsl.SectionEntry[] => [
  [cx - w / 2, cy - h / 2],
  [cx + w / 2, cy - h / 2],
  [cx + w / 2, cy + h / 2],
  [cx - w / 2, cy + h / 2],
];

const circleSection = (r: number, cx = 0, cy = 0): dsl.SectionEntry[] => [
  [cx + r, cy],
  { through: [cx, cy + r] },
  [cx - r, cy],
  { through: [cx, cy - r] },
];

describe("Phase 4A: extrude({ outer, holes }, height)", () => {
  test("emits Op::Extrude with holes and stamps extrude-holes (and section-curves when curved)", () => {
    const plate = extrude({ outer: rect(60, 40), holes: [circleSection(5, -15, 0), rect(8, 8, 15, 0)] }, 4);
    const doc = build(plate);
    const node = doc.nodes[doc.root];
    expect(node.op).toBe("extrude");
    expect(Array.isArray(node.holes)).toBe(true);
    expect((node.holes as unknown[]).length).toBe(2);
    const features = (doc.requires ?? []).map((r) => r.feature);
    expect(features).toContain("extrude-holes");
    expect(features).toContain("section-curves");
  });

  test("omits holes field and does not stamp extrude-holes when holes is empty", () => {
    const plain = extrude({ outer: rect(40, 20), holes: [] }, 4);
    const doc = build(plain);
    expect(doc.nodes[doc.root].holes).toBeUndefined();
    expect(doc.requires).toBeUndefined();
  });

  test("eager outer face() and hull still work on holed extrude", () => {
    const plate = extrude({ outer: rect(60, 40), holes: [circleSection(5, 0, 0)] }, 6);
    const top = plate.face("+z");
    expect(top.origin).toEqual([0, 0, 3]);
    expect(top.z).toEqual([0, 0, 1]);
  });

  test("refuses draft != 0 with holes, unknown keys, and invalid holes", () => {
    expect(() => extrude({ outer: rect(40, 40), holes: [rect(10, 10)] }, 4, { draft: 5 })).toThrow(/does not support draft/i);
    expect(() => extrude({ profile: rect(40, 40), holes: [rect(10, 10)] } as unknown as dsl.ExtrudeRegion, 4)).toThrow(/outer/);
    expect(() => extrude({ outer: rect(40, 40), holes: rect(10, 10) as unknown as dsl.SectionEntry[][] }, 4)).toThrow(/list of section profiles/i);
  });
});

describe("Phase 4A: composable multi-body groups (group({ ... }))", () => {
  test("emits Op::Group + Op::Place + Op::GroupMember and stamps composable-groups + body-groups", () => {
    const pcb = box(40, 25, 1.6).material({ color: "#1d6f42" }).bought("MCU PCB");
    const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).material({ color: "#b8bec8" }).bought("USB-C");
    const board = group({ pcb, usb }).anchor("usb", usb.face("+x"));
    const placed = board.in(frame(0, 0, 10).tilt(15, "+y"), "bottom");
    const tray = box(60, 40, 4).at(0, 0, 2);

    const doc = build({
      tray,
      board: placed,
      checks: [{ clear: ["tray", "board"], atLeast: 1 }],
    });

    const features = (doc.requires ?? []).map((r) => r.feature);
    expect(features).toContain("composable-groups");
    expect(features).toContain("body-groups");
    expect(features).toContain("frame-ref");
    expect(features).toContain("body-process");

    const rootNode = doc.nodes[doc.root] as { op: string; bodies: Record<string, unknown>[] };
    expect(rootNode.op).toBe("bodies");
    expect(rootNode.bodies.map((b) => b.name)).toEqual(["tray", "pcb", "usb"]);
    expect(rootNode.bodies[1].group).toEqual(["board"]);
    expect(rootNode.bodies[1].bought).toBe("MCU PCB");
    expect(rootNode.bodies[2].group).toEqual(["board"]);
    expect(rootNode.bodies[2].bought).toBe("USB-C");

    // Both members extract from the same single Op::Place node.
    const pcbMember = doc.nodes[rootNode.bodies[1].child as number];
    const usbMember = doc.nodes[rootNode.bodies[2].child as number];
    expect(pcbMember.op).toBe("group_member");
    expect(usbMember.op).toBe("group_member");
    expect(pcbMember.group).toBe(usbMember.group);
    expect(doc.nodes[pcbMember.group as number].op).toBe("place");
  });

  test("can be returned directly as root and preserves marks and printedTogether", () => {
    const base = box(30, 20, 2).printedUp("+z");
    const stripe = box(20, 4, 0.6).at(0, 0, 1.3).printedUp("+z");
    const panel = box(30, 20, 3).at(0, 0, 6).made(sheet(3));
    const g = group({ tag: printedTogether({ base, stripe }), panel }).rotate("z", 90).at(5, 0, 0);
    const doc = build(g);
    const rootNode = doc.nodes[doc.root] as { op: string; bodies: Record<string, unknown>[] };
    expect(rootNode.op).toBe("bodies");
    expect(rootNode.bodies.map((b) => b.name)).toEqual(["base", "stripe", "panel"]);
    expect(rootNode.bodies[0].printed_together).toBe("tag");
    expect(rootNode.bodies[1].printed_together).toBe("tag");
    expect((rootNode.bodies[2].made as { thickness_mm: number }).thickness_mm).toBe(3);
  });

  test("extracting a body with .body() lets it cut clearance while keeping the group intact", () => {
    const pcb = box(40, 25, 1.6).bought("PCB");
    const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).bought("USB-C");
    const placed = group({ pcb, usb }).at(0, 0, 10);
    const shell = box(50, 35, 20).at(0, 0, 10).cut(placed.body("usb").offset(0.3));
    const doc = build({ shell, board: placed });
    expect(doc.nodes.some((n) => n.op === "group_member")).toBe(true);
    expect(doc.nodes.some((n) => n.op === "difference")).toBe(true);
  });

  test("supports nested groups and member anchor propagation", () => {
    const pin = cylinder(2, 6).anchor("tip", frame(0, 0, 3));
    const block = box(10, 10, 4);
    const sub = group({ pin, block }).at(10, 0, 0);
    const outer = group({ sub, cap: box(12, 12, 2).at(10, 0, 4) }).rotate("z", 45);
    expect(Object.keys(outer.bodies())).toEqual(["pin", "block", "cap"]);
    // Anchor defined on pin propagates onto sub and outer.
    const mated = outer.mate(outer.anchor("tip"), frame(0, 0, 20));
    const doc = build({ asm: mated });
    const rootNode = doc.nodes[doc.root] as { bodies: Record<string, unknown>[] };
    expect(rootNode.bodies[0].group).toEqual(["asm", "sub"]);
    expect(rootNode.bodies[2].group).toEqual(["asm"]);
  });

  test("importPart supports returning a Group and .group() on multi-body parts", () => {
    const parts: Record<string, string> = {
      board: `
        const pcb = box(40, 25, 1.6).bought("PCB");
        const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).bought("USB-C");
        return { pcb, usb, checks: [{ touching: ["pcb", "usb"] }] };
      `,
      groupedBoard: `
        const pcb = box(40, 25, 1.6).bought("PCB");
        const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).bought("USB-C");
        return group({ pcb, usb }).anchor("usb", usb.face("+x"));
      `,
    };
    __parcadReadPartsWith((name) => parts[name], dsl as unknown as Record<string, unknown>);
    try {
      const imp = importPart("board");
      expect(imp.pcb).toBeInstanceOf(dsl.Shape);
      const asGroup = (imp as unknown as { group(): dsl.Group }).group().at(0, 0, 5);
      const doc1 = build({ board: asGroup });
      expect((doc1.nodes[doc1.root] as { bodies: { name: string }[] }).bodies.map((b) => b.name)).toEqual(["pcb", "usb"]);

      const impGroup = importPart("groupedBoard") as unknown as dsl.Group;
      expect(impGroup).toBeInstanceOf(dsl.Group);
      const moved = impGroup.mate(impGroup.anchor("usb"), frame(0, 0, 20));
      const doc2 = build({ board: moved });
      expect((doc2.nodes[doc2.root] as { bodies: { name: string }[] }).bodies.map((b) => b.name)).toEqual(["pcb", "usb"]);
    } finally {
      __parcadReadPartsWith(undefined, {});
    }
  });

  test("refuses single-solid operations on a Group with an actionable message naming its bodies", () => {
    const g = group({ pcb: box(40, 25, 1.6), usb: box(9, 7.5, 3.2).at(16, 0, 2.4) });
    expect(() => (g as unknown as { fillet(r: number): unknown }).fillet(1)).toThrow(/pcb, usb.*filleted.*\.body\("pcb"\)/i);
    expect(() => (g as unknown as { chamfer(d: number): unknown }).chamfer(1)).toThrow(/pcb, usb.*chamfered/i);
    expect(() => (g as unknown as { shell(t: number): unknown }).shell(2)).toThrow(/pcb, usb.*shelled/i);
    expect(() => (g as unknown as { offset(d: number): unknown }).offset(1)).toThrow(/pcb, usb.*offset/i);
    expect(() => union(box(10, 10, 10), g as unknown as dsl.Shape)).toThrow(/pcb, usb.*\.body\("pcb"\)/i);
    expect(() => box(10, 10, 10).cut(g as unknown as dsl.Shape)).toThrow(/pcb, usb.*\.body\("pcb"\)/i);
    expect(() => intersect(box(10, 10, 10), g as unknown as dsl.Shape)).toThrow(/pcb, usb.*\.body\("pcb"\)/i);
  });
});
