import { describe, expect, test } from "bun:test";
import { box, build, type Shape } from "./dsl";

describe("a smooth", () => {
  const last = (shape: Shape) => build(shape).nodes.at(-1);
  const uprights = box(40, 30, 10).edges("|Z");

  test("is a curvature fillet on the node, with the reach only when one is given", () => {
    const plain = { op: "fillet", child: 0, radius: 4, selector: "|Z", recipe: { continuity: "curvature" } };
    expect(last(uprights.smooth(4))).toEqual(plain);
    expect(last(uprights.smooth(4, { reach: 2 }))).toEqual({ ...plain, recipe: { continuity: "curvature", reach: 2 } });
  });

  test("builds what scripts of before 2027 wrote", () => {
    const plain = last(uprights.smooth(4));
    expect(last(uprights.squircle(4))).toEqual(plain!);
    const before = { continuity: "curvature", corner: "rollingBall" } as const;
    expect(last(uprights.fillet(4, before))).toMatchObject({ recipe: before });
    // @ts-expect-error its type no longer lists them, and the script still runs
    expect(last(uprights.smooth(4, before))).toMatchObject({ recipe: before });
  });

  test("says what its reach may be, and that a fillet has none", () => {
    expect(() => uprights.smooth(4, { reach: 3 })).toThrow("1.25 to 2");
    // @ts-expect-error the mistake under test
    expect(() => uprights.smooth(4, { weight: 0.5 })).toThrow("weight is not an option. smooth(4) alone");
    // @ts-expect-error likewise
    expect(() => uprights.smooth(4, 1.5)).toThrow("smooth takes { reach }");
    // @ts-expect-error likewise
    expect(() => uprights.fillet(4, { reach: 1.5 })).toThrow("smooth(radius, { reach })");
  });
});
