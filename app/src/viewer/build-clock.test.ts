import { afterAll, afterEach, expect, setSystemTime, spyOn, test } from "bun:test";

import { startClock, stopClock } from "./build-clock";

let tick: (() => void) | undefined;
const started = spyOn(globalThis, "setInterval").mockImplementation(((run: () => void) => ((tick = run), { run })) as unknown as typeof setInterval);
const stopped = spyOn(globalThis, "clearInterval").mockImplementation(((timer: { run: () => void } | undefined) => {
  if (timer?.run === tick) tick = undefined;
}) as unknown as typeof clearInterval);

afterEach(() => {
  stopClock();
  setSystemTime();
});

afterAll(() => {
  started.mockRestore();
  stopped.mockRestore();
});

const at = (seconds: number) => {
  setSystemTime(new Date(1_000_000 + seconds * 1000));
  tick?.();
};

test("a wait is said from the third second, and only while it lasts", () => {
  const said: string[] = [];
  setSystemTime(new Date(1_000_000));
  const arrived = startClock((words) => said.push(words));
  at(1);
  at(2);
  expect(said).toEqual([]);
  at(3);
  at(14);
  arrived();
  at(15);
  expect(said).toEqual(["Building the part… 3 s", "Building the part… 14 s"]);
});

test("a part that arrives late does not stop the clock of the one opened after it", () => {
  const said: string[] = [];
  setSystemTime(new Date(1_000_000));
  const first = startClock(() => said.push("first"));
  startClock(() => said.push("second"));
  first();
  at(5);
  expect(said).toEqual(["second"]);
  expect(started).toHaveBeenCalled();
  expect(stopped).toHaveBeenCalled();
});
