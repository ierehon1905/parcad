/**
 * `printedTogether`: bodies that print as one object in several colours. The
 * graph carries the object's name on each body; `threemf.rs` gathers them.
 */
import { describe, expect, test } from "bun:test";
import { box, build, cylinder, printedTogether } from "./dsl";

type Body = { name: string; printed_together?: string };
const bodiesOf = (doc: ReturnType<typeof build>) => (doc.nodes[doc.root] as { bodies: Body[] }).bodies;

describe("printedTogether", () => {
  const base = () => box(40, 20, 3).at(0, 0, 1.5).material({ color: "#202020" });
  const stripe = () => box(30, 4, 0.6).at(0, 0, 3.3).material({ color: "#3cb043" });

  test("each body inside keeps its own name and carries the object's, beside a body of its own", () => {
    const doc = build({ tag: printedTogether({ base: base(), stripe: stripe() }), lid: box(10, 10, 2).at(40, 0, 1) } as never);
    expect(bodiesOf(doc).map((b) => [b.name, b.printed_together])).toEqual([
      ["base", "tag"],
      ["stripe", "tag"],
      ["lid", undefined],
    ]);
    expect(doc.requires?.map((r) => r.feature)).toEqual(["printed-together"]);
  });

  test("checks name the bodies inside an object by their own names", () => {
    const doc = build({ tag: printedTogether({ base: base(), stripe: stripe() }), checks: [{ touching: ["base", "stripe"] }] } as never);
    expect(doc.checks).toEqual([{ touching: ["base", "stripe"] }]);
  });

  test("an object of one body, a value that is not a shape, and a name used twice are refused with the fix", () => {
    expect(() => printedTogether({ base: base() })).toThrow("two or more bodies");
    expect(() => printedTogether({ base: base(), logo: 3 } as never)).toThrow('body "logo" is not a shape');
    expect(() => printedTogether([base(), stripe()] as never)).toThrow("printedTogether({ base, logo })");
    expect(() => build({ tag: printedTogether({ base: base(), stripe: stripe() }), base: cylinder(2, 2) } as never)).toThrow(
      'two bodies are both named "base", one inside printedTogether "tag"',
    );
  });

  test("a reference inside an object is refused, since only printed bodies go in one", () => {
    expect(() => build({ tag: printedTogether({ base: base(), coin: stripe().reference() }) } as never)).toThrow(
      'body "coin" prints together in "tag" but is a reference',
    );
  });
});
