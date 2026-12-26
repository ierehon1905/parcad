/**
 * Bodies in groups: an object inside the returned one. A group is a name and a
 * place in the tree; the bodies in it keep their own names, and nothing built
 * or printed depends on it.
 */
import { describe, expect, it } from "bun:test";

import { box, build, cylinder, printedTogether } from "./dsl";

type Body = { name: string; group?: string[]; printed_together?: string };
const bodiesOf = (doc: ReturnType<typeof build>) => (doc.nodes[doc.root] as unknown as { bodies: Body[] }).bodies;
const plate = (x: number) => box(4, 4, 4).at(x, 0, 0);
const made = (root: unknown) => build(root as never);

describe("groups of bodies", () => {
  it("keep each body's own name, with the groups it is in outermost first", () => {
    const doc = made({ base: plate(0), display: { ring: plate(10), case: { front: plate(20) } } });
    expect(bodiesOf(doc).map((b) => [b.name, b.group])).toEqual([
      ["base", undefined],
      ["ring", ["display"]],
      ["front", ["display", "case"]],
    ]);
    expect(doc.requires?.map((r) => r.feature)).toContain("body-groups");
  });

  it("change nothing else in the graph", () => {
    const flat = made({ base: plate(0), ring: plate(10) });
    const grouped = made({ base: plate(0), display: { ring: plate(10) } });
    const without = JSON.parse(JSON.stringify(grouped, (key, value) => (key === "group" || key === "requires" ? undefined : value)));
    expect(without).toEqual(JSON.parse(JSON.stringify(flat)));
  });

  it("hold a printedTogether, whose bodies are in both", () => {
    const doc = made({ face: { dial: printedTogether({ plate: plate(0), numbers: plate(4) }) }, back: plate(20) });
    expect(bodiesOf(doc)[0]).toMatchObject({ name: "plate", group: ["face"], printed_together: "dial" });
  });

  it("refuse a name that could mean two things", () => {
    expect(() => made({ ring: plate(0), display: { ring: plate(10) } })).toThrow('two bodies are both named "ring", one in the group "display"');
    expect(() => made({ display: { display: plate(0) } })).toThrow('"display" names a body and a group');
    expect(() => made({ left: { screws: { a: plate(0) } }, right: { screws: { b: plate(9) } } })).toThrow('two groups are both named "screws"');
    expect(() => made({ dial: { a: plate(0) }, face: { dial: printedTogether({ b: plate(9), c: plate(13) }) } })).toThrow('"dial" names a printedTogether and a group');
  });

  it("refuse what is not a body, naming the group", () => {
    expect(() => made({ lid: { shape: plate(0), colour: "red" } })).toThrow('body "colour" is not a shape (it is a string); every value in the group "lid"');
    expect(() => made({ hinge: { pin: plate(0), checks: [] } })).toThrow('the group "hinge" holds "checks", which is about the whole part; write it beside the bodies, return { bodies: { hinge }, checks }');
  });
});

describe("a group's edges", () => {
  it("refuse an empty one, which would be a body gone without a word", () => {
    expect(() => made({ base: plate(0), lid: {} })).toThrow('"lid" is an empty object, neither a body nor a group of any');
    const has = [].length > 0;
    expect(bodiesOf(made({ base: plate(0), ...(has ? { lid: { top: plate(9) } } : {}) })).map((b) => b.name)).toEqual(["base"]);
  });

  it("refuse a mechanism inside one, saying where it goes", () => {
    const mechanism = { lid: { turns: { about: "y", at: [0, 0, 0], degrees: [0, 9] } } };
    expect(() => made({ base: plate(0), hinge: { lid: plate(9), mechanism } })).toThrow('the group "hinge" holds "mechanism", which is about the whole part');
  });

  it("refuse one object name in two groups, which would print as one object", () => {
    const pair = (a: string, b: string, x: number) => ({ tag: printedTogether({ [a]: plate(x), [b]: plate(x + 4) }) });
    expect(() => made({ near: pair("p", "q", 0), far: pair("r", "s", 20) })).toThrow('two printedTogether objects are both named "tag"');
  });
});

describe("a group's name in a check", () => {
  const part = (check: unknown) => made({ cable: plate(0), wires: { red: plate(10), black: plate(20) }, pin: cylinder(1, 2).at(30, 0, 0), checks: [check] });

  it("is kept as written where every body is read", () => {
    const check = { clear: ["cable", "wires"], atLeast: 2 };
    expect(part(check).checks).toEqual([check] as never);
    const slide = { slides: { body: "pin", along: "z", mm: [0, 5] }, clearOf: ["wires"] };
    expect(part(slide).checks).toEqual([slide] as never);
  });

  it("is refused where one body is, naming those in it", () => {
    expect(() => part({ touching: ["cable", "wires"] })).toThrow(
      'check 1 touching reads one body against another, and "wires" is a group; name one of "red" and "black"',
    );
    expect(() => part({ slides: { body: "wires", along: "z", mm: [0, 5] } })).toThrow('check 1 slides moves one body, and "wires" is a group');
  });

  it("is listed when a name is neither", () => {
    expect(() => part({ clear: ["cable", "wire"] })).toThrow('names a body "wire" the returned object does not have; its bodies are "cable", "red", "black" and "pin", in the groups "wires"');
  });

  it("is refused in a mechanism, saying how the rest of the group rides", () => {
    const mechanism = { wires: { slides: { along: "z", mm: [0, 5] } } };
    expect(() => made({ cable: plate(0), wires: { red: plate(10) }, mechanism })).toThrow('and "wires" is a group; name one of "red"');
  });
});
