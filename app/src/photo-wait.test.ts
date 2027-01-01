import { expect, test } from "bun:test";

import { waited } from "./photo-wait";

test("a short wait says nothing, and a long one how much is left of the build", () => {
  expect(waited(900, 9_000)).toBeUndefined();
  expect(waited(1_000, 9_000)).toMatchObject({ leftS: 8 });
  expect(waited(8_900, 9_000)).toMatchObject({ leftS: 1 });
});

test("the bar only goes forward, and never says it is done", () => {
  const shares = Array.from({ length: 200 }, (_, i) => waited(1_000 + i * 100, 9_000)!.share!);
  expect(shares.every((share, i) => i === 0 || share >= shares[i - 1]!)).toBe(true);
  expect(Math.max(...shares)).toBeLessThan(1);
});

test("past the estimate, or without one, it says how long it has been", () => {
  expect(waited(12_400, 9_000)).toEqual({ share: 0.95, beenS: 12 });
  expect(waited(4_000, undefined)).toEqual({ beenS: 4 });
  expect(waited(4_000, 60)).toEqual({ beenS: 4 });
});
