import { expect, test } from "bun:test";

import { Sight } from "./sight";

/** A page and its browser, which answers `ask` with what is so only while `answers`. */
function page() {
  const at = { onScreen: true, visible: true, answers: true, timers: [] as (() => void)[] };
  const sight: Sight = new Sight(
    () => at.visible,
    () => void (at.answers && sight.heard(at.onScreen)),
    (then) => at.timers.push(then),
  );
  const wait = () => at.timers.splice(0).forEach((then) => then());
  return { at, sight, wait };
}

test("a page told it is off the screen and never that it is back finds out by itself", async () => {
  const { at, sight, wait } = page();
  sight.heard(false);
  expect(sight.seen).toBe(false);
  const back = sight.inSight().then(() => "back");
  at.onScreen = false;
  wait();
  expect(sight.seen).toBe(false);
  at.onScreen = true;
  wait();
  expect(await back).toBe("back");
  expect(at.timers).toEqual([]);
});

test("a press on the page is proof that it is seen", () => {
  const { at, sight } = page();
  sight.heard(false);
  at.answers = false;
  sight.touched();
  expect(sight.seen).toBe(true);
});

test("a hidden page is out of sight wherever it stands", () => {
  const { at, sight } = page();
  at.visible = false;
  sight.again();
  expect(sight.seen).toBe(false);
});
