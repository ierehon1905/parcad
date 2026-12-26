import { expect, test } from "bun:test";

import type { PackedPhoto } from "../photo-tracer";
import { type Asking, Refused, whole } from "./pieces";

const SCENE = "abcdefghij";
const photo = (of: string): PackedPhoto => ({ format: "f", still: "", sky_turns: false, layout: {} as PackedPhoto["layout"], scene: SCENE.slice(0, 2), rest: { of, pieces: 5 }, offers: { scenes: [], materials: [], printed_in_lines: [] } });

/** A chat that passes each call on to `answer`, and what the page asked it for. */
function chat(of: string, answer: (at: number, time: number) => Promise<string>) {
  const asked: number[] = [];
  const shares: number[] = [];
  const asking: Asking = {
    first: async () => {
      asked.push(0);
      return photo(of);
    },
    piece: (_, at) => {
      asked.push(at);
      return answer(at, asked.filter((was) => was === at).length);
    },
    inSight: async () => {},
    pause: async () => {},
    says: (share) => shares.push(share),
  };
  return { asked, shares, asking };
}
const piece = async (at: number) => SCENE.slice(2 * at, 2 * at + 2);

test("the pieces make the scene, and say how much of it is here", async () => {
  const { asked, shares, asking } = chat("whole", piece);
  expect(await whole(asking)).toMatchObject({ scene: SCENE, rest: undefined });
  expect(asked).toEqual([0, 1, 2, 3, 4]);
  expect(shares).toEqual([0.2, 0.4, 0.6, 0.8, 1]);
});

test("a photo in one piece asks for no more", async () => {
  const { asking } = chat("one", () => Promise.reject(new Error("nothing more to ask for")));
  const one = { ...photo("one"), rest: undefined };
  expect(await whole({ ...asking, first: async () => one })).toBe(one);
});

test("an answer lost while the page was out of sight is asked for again once it is back", async () => {
  let back = () => {};
  const { asked, asking } = chat("lost", (at, time) => (at === 3 && time === 1 ? Promise.reject(new Error("timed out")) : piece(at)));
  const photographed = whole({ ...asking, inSight: () => new Promise((resolve) => (back = resolve)) });
  await Bun.sleep(5);
  expect(asked).toEqual([0, 1, 2, 3, 4]);
  back();
  expect((await photographed).scene).toBe(SCENE);
  expect(asked.slice(5)).toEqual([0, 3]);
});

test("a photo that stopped goes on from the pieces it has", async () => {
  const stopped = chat("stopped", (at) => (at >= 3 ? Promise.reject(new Error("the chat closed")) : piece(at)));
  await expect(whole(stopped.asking)).rejects.toThrow("the chat closed");
  const again = chat("stopped", piece);
  expect((await whole(again.asking)).scene).toBe(SCENE);
  expect(again.asked).toEqual([0, 3, 4]);
});

test("a piece that comes after the photo stopped is kept, and says nothing", async () => {
  let late = (_: string) => {};
  const { shares, asked, asking } = chat("late", (at) => (at === 1 ? new Promise((resolve) => (late = resolve)) : Promise.reject(new Error("the chat closed"))));
  await expect(whole(asking)).rejects.toThrow("the chat closed");
  const [said, sent] = [shares.length, asked.length];
  late(SCENE.slice(2, 4));
  await Bun.sleep(5);
  expect([shares.length, asked.length]).toEqual([said, sent]);
});

test("what the server refuses is not asked for again", async () => {
  const { asked, asking } = chat("refused", piece);
  const first = async () => {
    asked.push(0);
    throw new Refused("hide some bodies");
  };
  await expect(whole({ ...asking, first })).rejects.toThrow("hide some bodies");
  expect(asked).toEqual([0]);
});

test("a part saved between two pieces is photographed as it is now", async () => {
  let of = "before";
  const { asking } = chat("before", (at) => (of === "before" && at === 2 ? ((of = "after"), Promise.reject(new Error("no longer kept"))) : piece(at)));
  expect((await whole({ ...asking, first: async () => photo(of) })).scene).toBe(SCENE);
});
