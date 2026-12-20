import { expect, test } from "bun:test";

import { leftAbove, type Seen, steadyHeight } from "./visible-height";

const steady = () => new Promise((resolve) => setTimeout(resolve, 200));
const open: Seen = { height: 664, scale: 1, page: 664, panned: 0 };
const typing: Seen = { height: 365, scale: 1, page: 664, panned: 0 };

function phone() {
  const on = { seen: open, taken: [] as (number | undefined)[], tops: 0 };
  const follow = steadyHeight(() => on.seen, (height) => on.taken.push(height), () => (on.tops += 1));
  return { on, see: (seen: Partial<Seen>) => ((on.seen = { ...on.seen, ...seen }), follow.moved()) };
}

test("a keyboard is what takes more of the page than a browser's own bars, and a zoom takes none of it", () => {
  expect(leftAbove(open)).toBeUndefined();
  expect(leftAbove({ ...open, height: 610 })).toBeUndefined();
  expect(leftAbove(typing)).toBe(365);
  expect(leftAbove({ ...open, height: 332, scale: 2 })).toBeUndefined();
  expect(leftAbove({ ...typing, height: 292, scale: 1.25 })).toBe(365);
});

test("the window makes room for the keyboard at once, and takes it back once the keyboard has gone", async () => {
  const { on, see } = phone();
  see(typing);
  expect(on.taken).toEqual([365]);
  see(open);
  expect(on.taken).toEqual([365]);
  await steady();
  expect(on.taken).toEqual([365, undefined]);
});

test("a height that flickers while the person types lays nothing out again", async () => {
  const { on, see } = phone();
  see(typing);
  for (let key = 0; key < 10; key++) {
    see({ height: 664, panned: 120 });
    see({ height: 365, panned: 40 });
  }
  expect(on.taken).toEqual([365]);
  expect(on.tops).toBe(0);
  await steady();
  expect(on.taken).toEqual([365]);
  expect(on.tops).toBe(1);
});

test("a page zoomed with two fingers stays where the person moved it", async () => {
  const { on, see } = phone();
  see({ height: 332, scale: 2, panned: 90 });
  await steady();
  expect(on.taken).toEqual([]);
  expect(on.tops).toBe(0);
});
