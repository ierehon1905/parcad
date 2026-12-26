import { expect, test } from "bun:test";

import { leftAs, noLonger, photographing } from "./left-as";

const store = () => {
  const held = new Map<string, string>();
  return { getItem: (key: string) => held.get(key) ?? null, setItem: (key: string, value: string) => void held.set(key, value), removeItem: (key: string) => void held.delete(key) };
};
const look = { scene: "dark", material: "brass", layer_lines: false };

test("a part left in Photo is found as it was, for an hour", () => {
  const kept = store();
  photographing("Desk/knob", look, 0, kept);
  expect(leftAs("Desk/knob", 1_000, kept)).toEqual(look);
  expect(leftAs("Desk/lamp", 1_000, kept)).toBeUndefined();
  expect(leftAs("Desk/knob", 3_600_000, kept)).toBeUndefined();
  noLonger(kept);
  expect(leftAs("Desk/knob", 1_000, kept)).toBeUndefined();
});

test("a page that may keep nothing opens on the model", () => {
  photographing("knob", look, 0, undefined);
  expect(leftAs("knob", 0, undefined)).toBeUndefined();
});
