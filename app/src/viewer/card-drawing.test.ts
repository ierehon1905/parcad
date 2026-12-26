import { expect, test } from "bun:test";

import { type Asking, type Card, CardDrawing, type Drawn } from "./card-drawing";

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));
const at = (path: string, place: number): Card => ({ key: `${path}@1`, path, place: () => place });

/** A server that draws whatever it is asked for, unless told otherwise. */
function server(answer: (paths: string[], signal: AbortSignal) => Promise<Drawn> = async (paths) => ({ pictures: Object.fromEntries(paths.map((path) => [path, `picture of ${path}`])) })) {
  const asked: string[][] = [];
  const pictures = new Map<string, string>();
  const without: string[] = [];
  const pauses: number[] = [];
  let ended = 0;
  const around: Asking = {
    ask: (paths, signal) => {
      asked.push(paths);
      return answer(paths, signal);
    },
    inSight: async () => {},
    pause: async (ms) => void pauses.push(ms),
    drew: (drawn, none) => {
      for (const [key, url] of drawn) pictures.set(key, url);
      without.push(...none);
    },
    ended: () => void ended++,
  };
  return { asked, pictures, without, pauses, ended: () => ended, drawing: new CardDrawing(around) };
}

test("the cards on the screen are drawn from the top down, a few first and then many at a call", async () => {
  const { asked, pictures, drawing } = server();
  for (const [path, place] of [["i", 9], ["f", 6], ["h", 8], ["g", 7], ["b", 2], ["a", 1], ["e", 5], ["d", 4], ["c", 3]] as const) drawing.appear(at(path, place));
  await settle();
  expect(asked).toEqual([["a", "b", "c", "d"], ["e", "f", "g", "h", "i"]]);
  expect(pictures.get("a@1")).toBe("picture of a");
});

test("a part shown twice is drawn once, and one scrolled away is not drawn", async () => {
  const { asked, drawing } = server();
  const gone = at("gone", 2);
  drawing.appear(at("a", 1));
  drawing.appear(gone);
  drawing.appear(at("a", 9));
  drawing.leave(gone);
  await settle();
  expect(asked).toEqual([["a"]]);
});

test("what the server did not reach is asked for again, and what has no picture is not", async () => {
  const { asked, without, drawing } = server(async ([first]) => (first === "broken" ? { undrawable: ["broken"] } : { pictures: { [first!]: "p" } }));
  for (const card of [at("a", 1), at("broken", 2), at("c", 3)]) drawing.appear(card);
  await settle();
  expect(asked).toEqual([["a", "broken", "c"], ["broken", "c"], ["c"]]);
  expect(without).toEqual(["broken@1"]);
});

test("a slow part waits for all the others, and is then asked for alone", async () => {
  const { asked, pictures, drawing } = server(async (paths) =>
    paths.length > 1 && paths.includes("slow") ? { slow: ["slow"], pictures: { a: "p" } } : { pictures: Object.fromEntries(paths.map((path) => [path, "p"])) },
  );
  for (const [path, place] of [["slow", 1], ["a", 2], ["b", 3], ["c", 4], ["d", 5]] as const) drawing.appear(at(path, place));
  await settle();
  expect(asked).toEqual([["slow", "a", "b", "c"], ["b", "c", "d"], ["slow"]]);
  expect(pictures.has("slow@1")).toBe(true);
});

test("opening a part lets the server go at once, and coming back goes on", async () => {
  let let_go = false;
  let first = true;
  const { asked, pictures, drawing } = server((paths, signal) => {
    if (!first) return Promise.resolve({ pictures: { [paths[0]!]: "p" } });
    first = false;
    return new Promise((_, reject) => signal.addEventListener("abort", () => ((let_go = true), reject(new Error("aborted")))));
  });
  drawing.appear(at("a", 1));
  await settle();
  drawing.hold();
  await settle();
  expect(let_go).toBe(true);
  expect(asked.length).toBe(1);
  drawing.resume();
  await settle();
  expect(asked.length).toBe(2);
  expect(pictures.get("a@1")).toBe("p");
});

test("a server that keeps failing, or has drawn enough, is asked no more", async () => {
  const failing = server(async () => Promise.reject(new Error("busy")));
  failing.drawing.appear(at("a", 1));
  await settle();
  expect(failing.asked.length).toBe(3);
  expect(failing.pauses).toEqual([5_000, 10_000]);
  expect(failing.ended()).toBe(1);

  const spent = server(async () => ({ pictures: { a: "p" }, enough: true }));
  spent.drawing.appear(at("a", 1));
  spent.drawing.appear(at("b", 2));
  await settle();
  expect(spent.asked.length).toBe(1);
  expect(spent.pictures.get("a@1")).toBe("p");
  expect(spent.ended()).toBe(1);
});
