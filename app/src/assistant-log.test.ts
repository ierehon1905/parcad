import { expect, test } from "bun:test";

import { applied, type Exchange } from "./assistant-log";
import type { AssistantEvent } from "./backend";

const asked: Exchange = { prompt: "A wall hook", steps: [], text: "", doing: { label: "Starting" } };
const after = (events: AssistantEvent[], from: Exchange = asked) => events.reduce(applied, from);

test("each call is a step, running until its result says how it went", () => {
  const building = after([
    { type: "status", text: "Thinking" },
    { type: "tool", id: "t1", name: "evaluate_part", label: "Building and measuring" },
  ]);
  expect(building.steps).toEqual([{ id: "t1", label: "Building and measuring", state: "running", summary: "" }]);
  expect(building.doing).toBeUndefined();

  const built = applied(building, { type: "tool_done", id: "t1", ok: true, summary: "80 × 50 × 6 mm · checks passed" });
  expect(built.steps).toEqual([{ id: "t1", label: "Building and measuring", state: "ok", summary: "80 × 50 × 6 mm · checks passed" }]);
  expect(built.doing).toEqual({ label: "Thinking" });

  const refused = after(
    [
      { type: "tool", id: "t2", name: "save_project", label: "Saving the part" },
      { type: "tool_done", id: "t2", ok: false, summary: "no such op `chamferr`" },
    ],
    built,
  );
  expect(refused.steps.map((step) => step.state)).toEqual(["ok", "failed"]);
});

test("between calls the model is thinking, or writing the next one, by how much", () => {
  const thinking = after([{ type: "thinking", delta: "A hook " }, { type: "thinking", delta: "needs a plate." }]);
  expect(thinking.doing).toEqual({ label: "Thinking" });
  const writing = after(
    [
      { type: "writing", name: "save_project", label: "Writing the part", chars: 400 },
      { type: "writing", name: "save_project", label: "Writing the part", chars: 1240 },
    ],
    thinking,
  );
  expect(writing.doing).toEqual({ label: "Writing the part", chars: 1240 });
});

test("words before a call are dropped, and the last turn's are replaced by the result", () => {
  const talking = after([
    { type: "text", delta: "Let me build " },
    { type: "text", delta: "it." },
  ]);
  expect(talking.text).toBe("Let me build it.");
  const called = applied(talking, { type: "tool", id: "t1", name: "evaluate_part", label: "Building and measuring" });
  expect(called.text).toBe("");

  const done = after(
    [
      { type: "tool_done", id: "t1", ok: true, summary: "" },
      { type: "text", delta: "A hook for a 20 mm handle.\nCheck: screws are 4 mm" },
      { type: "done", result: { project: "wall-hook", summary: "A hook for a 20 mm handle.", check_first: ["screws are 4 mm"], seconds: 48 } },
    ],
    called,
  );
  expect(done).toMatchObject({
    text: "",
    doing: undefined,
    result: { summary: "A hook for a 20 mm handle.", check_first: ["screws are 4 mm"], seconds: 48 },
  });
});

test("a job that is stopped or fails says so and is doing nothing", () => {
  const working = after([{ type: "thinking", delta: "…" }]);
  expect(applied(working, { type: "stopped" })).toMatchObject({ stopped: true, doing: undefined });
  expect(applied(working, { type: "error", message: "stopped after 40 turns without a finished part" })).toMatchObject({
    error: "stopped after 40 turns without a finished part",
    doing: undefined,
  });
});
