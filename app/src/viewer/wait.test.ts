import { expect, test } from "bun:test";

import type { Told } from "./share";
import { Sight } from "./sight";
import { Wait, type Waited } from "./wait";

/** A page before one server, which answers each wait when the test says so. */
function page() {
  const waits: { version: string; signal: AbortSignal; answer: (reply?: Waited) => void }[] = [];
  const heard: (Told | undefined)[] = [];
  const drawn: string[] = [];
  const rests: number[] = [];
  const sight = new Sight(() => true, () => {}, () => {});
  const wait = new Wait(
    sight,
    {
      ask: (_, version, signal) =>
        new Promise((answer) => {
          signal.addEventListener("abort", () => answer(undefined));
          waits.push({ version, signal, answer });
        }),
      heard: (_, sharing) => heard.push(sharing),
      async redraw(_, version) {
        drawn.push(version);
        return "refused";
      },
    },
    async (ms) => rests.push(ms),
  );
  const settled = () => new Promise((resolve) => setTimeout(resolve, 0));
  return { waits, heard, drawn, rests, sight, wait, settled };
}

test("the page hears who has signed in from the wait, and asks again", async () => {
  const { waits, heard, drawn, wait, settled } = page();
  void wait.on("hook", "a");
  await settled();
  waits[0]!.answer({ changed: false, version: "a", sharing: { shares: true, guest: true } });
  await settled();
  waits[1]!.answer({ changed: false, version: "a", sharing: { shares: true } });
  await settled();
  expect(heard).toEqual([{ shares: true, guest: true }, { shares: true }]);
  expect([waits.length, drawn.length]).toEqual([3, 0]);
  wait.stop();
});

test("a page out of sight lets its wait go, and asks at once on coming back", async () => {
  const { waits, rests, sight, wait, settled } = page();
  void wait.on("hook", "a");
  await settled();
  sight.heard(false);
  await settled();
  expect([waits[0]!.signal.aborted, waits.length]).toEqual([true, 1]);
  sight.heard(true);
  await settled();
  expect([waits.length, rests.length]).toEqual([2, 0]);
  wait.stop();
});

test("a call goes ahead of the wait, which is asked again once it is answered", async () => {
  const { waits, wait, settled } = page();
  void wait.on("hook", "a");
  await settled();
  let answer = (_: string) => {};
  const call = wait.ahead(() => new Promise<string>((resolve) => (answer = resolve)));
  await settled();
  expect([waits[0]!.signal.aborted, waits.length]).toEqual([true, 1]);
  answer("the link");
  expect(await call).toBe("the link");
  await settled();
  expect(waits.length).toBe(2);
  wait.stop();
});

test("a save is drawn, and one that does not build is waited past", async () => {
  const { waits, drawn, wait, settled } = page();
  void wait.on("hook", "a");
  await settled();
  waits[0]!.answer({ changed: true, version: "b" });
  await settled();
  expect([drawn, waits[1]!.version]).toEqual([["b"], "b"]);
  wait.stop();
});

test("a chat that never passes a wait on is not asked for ever", async () => {
  const { waits, rests, wait, settled } = page();
  void wait.on("hook", "a");
  for (let i = 0; i < 6; i++) {
    await settled();
    waits.at(-1)!.answer();
  }
  expect([waits.length, rests]).toEqual([4, [2_000, 4_000, 8_000, 16_000]]);
});
