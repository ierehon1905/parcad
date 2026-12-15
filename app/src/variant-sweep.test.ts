import { beforeEach, describe, expect, test } from "bun:test";
import type { EvaluationSnapshot } from "./state";
import * as variants from "./variant-sweep";

/** Steps each graph still takes before it is whole, and every call made. */
const steps = new Map<string, number>();
const calls: string[] = [];
let onStep: ((graph: string) => void) | undefined;

const host = {
  buildsAreCounted: false,
  measureAside: async (graph: unknown) => {
    const name = graph as string;
    calls.push(name);
    onStep?.(name);
    if (name === "broken") throw new Error("node 3 (fillet): too big");
    const left = (steps.get(name) ?? 1) - 1;
    steps.set(name, left);
    return { snapshot: { of: name }, measuring: left > 0 ? [{ field: "checks" }] : undefined, ms: 1 };
  },
  besideEachOther: async (stating: { name: string; same_in_every?: unknown }[]) => ({
    unequal: [`compared ${stating.map((v) => v.name).join(", ")}`],
    positions: [`${stating.filter((v) => v.same_in_every).length} state a body`],
  }),
} as variants.Host;

const madeIn = (...names: string[]) => {
  variants.declared.value = { default: names[0], built: names[0], variants: names.map((name) => ({ name, params: {} })) };
};
const build = async (name: string) => ({ graph: name, same: name === "c" ? undefined : [{ body: "stud", in_place: false }] });
const quiet = async () => {};

beforeEach(() => {
  variants.forgetPart();
  steps.clear();
  calls.length = 0;
  onStep = undefined;
});

describe("measuring the variants that are not on screen", () => {
  test("takes each to the end in the order declared, leaves the one already known, and then compares them", async () => {
    madeIn("a", "b", "c");
    variants.keep("a", { snapshot: {} as EvaluationSnapshot });
    steps.set("b", 3);
    await variants.measureTheRest(build, quiet, host);
    expect(calls).toEqual(["b", "b", "b", "c"]);
    expect([...variants.known.value.keys()]).toEqual(["a", "b", "c"]);
    expect(variants.unequal.value).toEqual(["compared a, b, c"]);
    expect(variants.positions.value).toEqual(["2 state a body"]);
    expect(variants.measuringNow.value).toBeUndefined();
  });

  test("an edit stops it, and what lands after is not kept", async () => {
    madeIn("a", "b", "c");
    steps.set("b", 5);
    onStep = (graph) => {
      if (graph === "b" && calls.length === 2) variants.forget();
    };
    variants.keep("a", { snapshot: {} as EvaluationSnapshot });
    await variants.measureTheRest(build, quiet, host);
    expect(calls).toEqual(["b", "b"]);
    expect(variants.known.value.size).toBe(0);
    expect(variants.unequal.value).toEqual([]);
  });

  test("one that does not build is kept with its refusal, and the rest still measured", async () => {
    madeIn("a", "broken", "c");
    variants.keep("a", { snapshot: {} as EvaluationSnapshot });
    await variants.measureTheRest(build, quiet, host);
    expect(variants.known.value.get("broken")).toEqual({ error: "node 3 (fillet): too big" });
    expect(variants.known.value.has("c")).toBe(true);
    expect(variants.unequal.value).toEqual(["compared a, c"]);
  });

  test("nothing is built for a part made in one, or where builds are counted against an account", async () => {
    await variants.measureTheRest(build, quiet, host);
    madeIn("a", "b");
    await variants.measureTheRest(build, quiet, { ...host, buildsAreCounted: true });
    expect(calls).toEqual([]);
  });
});

test("the part itself losing the variant on screen is told from a part it imports never having had it", () => {
  expect(variants.isGone('this part has no variant "tall"; its variants are "usual" and "small"')).toBe(true);
  expect(variants.isGone('variant "tall" was asked for, and this part declares no variants; it declares them beside its parameters')).toBe(true);
  expect(variants.isGone('the script threw at line 4:\nlid has no variant "tall"; its variants are "usual"\n   4 | importPart("lid", { variant: "tall" })')).toBe(false);
  expect(variants.isGone('variant "tall" was asked for, and lid declares no variants; it declares them beside its parameters')).toBe(false);
});

test("the variant on screen is the one chosen, or the one the part opens as", () => {
  expect(variants.shown.value).toBeUndefined();
  madeIn("usual", "small");
  expect(variants.shown.value).toBe("usual");
  variants.chosen.value = "small";
  expect(variants.shown.value).toBe("small");
  variants.forgetPart();
  expect(variants.shown.value).toBeUndefined();
});
