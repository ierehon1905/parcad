import { describe, expect, test } from "bun:test";
import { box, build, cone, cylinder, intersect, union } from "./dsl";

/** Values that mean nothing and used to build something all the same. */
describe("a size that means nothing", () => {
  const joined: [string, (blend: never) => unknown][] = [
    ["union", (blend) => union(box(9, 9, 9), box(5, 5, 20), { blend })],
    [".union", (blend) => box(9, 9, 9).union(box(5, 5, 20), { blend })],
    ["cut", (blend) => box(9, 9, 9).cut(cylinder(2, 20), { blend })],
    ["intersect", (blend) => intersect(box(9, 9, 9), cylinder(5, 20), { blend })],
  ];
  for (const [name, join] of joined) {
    test(`${name} refuses a blend that is no radius, and says what one is`, () => {
      expect(() => join(-1 as never)).toThrow("Got { blend: -1 }: a radius below zero rounds nothing, and a sharp seam is `blend` left out.");
      expect(() => join(Number.NaN as never)).toThrow("Got { blend: NaN }: NaN is usually arithmetic on a name that is undefined.");
      expect(() => join(Infinity as never)).toThrow("Got { blend: Infinity }: a size is a finite number.");
      expect(() => join("2" as never)).toThrow('Got { blend: "2" }: each is one plain number');
      expect(() => join(0 as never)).not.toThrow();
      expect(() => join(undefined as never)).not.toThrow();
    });
  }

  test("a cone whose radius is NaN is refused, not built without it", () => {
    expect(() => cone(Number.NaN, 5, 10)).toThrow("Got cone(NaN, 5, 10): NaN is usually arithmetic on a name that is undefined.");
    expect(() => (cone as (...a: unknown[]) => unknown)(8, 5)).toThrow("Got cone(8, 5, undefined): undefined is an argument left out");
    expect(build(cone(0, 5, 10)).nodes).toHaveLength(1);
  });
});
