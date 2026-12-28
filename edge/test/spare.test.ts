/** When the spare in Cloudflare sleeps: ../spare/src/index.ts with its container, clock and host answered here. */
import { afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";

import "./workers";

const { Spare } = await import("../spare/src/index");
// What a Worker has and Bun has not. Nothing here waits for it: the container stops at once.
Object.assign(globalThis, { scheduler: { wait: () => new Promise(() => {}) } });

const MINUTE = 60_000;
const NOW = Date.UTC(2026, 11, 28, 3);
const theirs = globalThis.fetch;
let home: boolean;

beforeEach(() => {
  home = true;
  setSystemTime(NOW);
  globalThis.fetch = (async () => {
    if (!home) throw new Error("no answer");
    return Response.json({ version: "1.0.0" });
  }) as unknown as typeof fetch;
});
afterEach(() => {
  setSystemTime();
  globalThis.fetch = theirs;
});

/** A container as the object sees it; `ways` lists what was asked of it. */
function machine(running: boolean) {
  const ways: string[] = [];
  let ended = () => {};
  const over = new Promise<void>((resolve) => (ended = resolve));
  const container = {
    running,
    images: { parcad: "registry/parcad@sha256:1" },
    start() {
      ways.push("start");
      container.running = true;
    },
    inspect: async () => ({ labels: { image: "registry/parcad@sha256:1" } }),
    monitor: () => over,
    signal(number: number) {
      ways.push(`signal ${number}`);
      container.running = false;
      ended();
    },
    destroy: async () => void ways.push("destroy"),
    setInactivityTimeout: async (time: number) => void ways.push(`awake for ${time / MINUTE} min`),
    getTcpPort: () => ({ fetch: async () => new Response("answered") }),
  };
  const alarms: number[] = [];
  const ctx = { container, storage: { setAlarm: async (at: number) => void alarms.push((at - NOW) / MINUTE) }, blockConcurrencyWhile: (work: () => Promise<void>) => work() };
  const object = new Spare(ctx as any, { HOST: "https://host.example", SETTINGS: "{}" } as any);
  return { object, ways, alarms };
}

test("an object that restarted beside its running server gives it its time again, and does not keep it up by looking", async () => {
  const { object, ways, alarms } = machine(true);
  expect(ways).toEqual(["awake for 10 min"]);
  await object.alarm();
  expect([ways.length, alarms]).toEqual([1, []]);
});

test("once the host is back, a server that got no work for 10 minutes stops, though a client holds a stream", async () => {
  const { object, ways, alarms } = machine(false);
  await object.fetch(new Request("https://host.example/mcp", { method: "POST", body: "{}" }));
  expect([ways, alarms]).toEqual([["start", "awake for 10 min"], [5]]);
  setSystemTime(NOW + 5 * MINUTE);
  await object.alarm();
  expect(alarms).toEqual([5, 10]);
  await object.fetch(new Request("https://host.example/mcp"));
  setSystemTime(NOW + 11 * MINUTE);
  await object.alarm();
  expect([ways.at(-1), alarms]).toEqual(["signal 15", [5, 10]]);
});

test("while the host is gone the server stays up for whoever is there", async () => {
  const { object, ways, alarms } = machine(false);
  home = false;
  await object.fetch(new Request("https://host.example/mcp"));
  setSystemTime(NOW + 40 * MINUTE);
  await object.alarm();
  expect([ways, alarms]).toEqual([["start", "awake for 10 min"], [5, 45]]);
});
