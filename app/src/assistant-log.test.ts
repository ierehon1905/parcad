import { expect, test } from "bun:test";

import { about, applied, asksAbout, type Exchange, keptLog, moved, NO_ADDRESS, ofPart, recent, restoredLog, whoseLog } from "./assistant-log";
import type { AssistantEvent } from "./backend";

const asked: Exchange = { prompt: "A wall hook", parts: ["hook"], steps: [], text: "", doing: { label: "Starting" } };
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

test("a reload keeps the finished requests, newest last, and one the host had not taken yet is not among them", () => {
  const done: Exchange = { prompt: "A hook", parts: ["hook"], steps: [{ id: "t1", label: "Saving the part", state: "ok", summary: "" }], text: "half a sentence", result: { summary: "A hook.", check_first: [], seconds: 9 } };
  const building: Exchange = { prompt: "Taller", parts: ["hook"], steps: [], text: "", doing: { label: "Thinking" } };
  const stopped: Exchange = { prompt: "A box", parts: ["hook"], steps: [], text: "", stopped: true };
  const kept = keptLog([done, building, stopped]);
  expect(kept.map((exchange) => exchange.prompt)).toEqual(["A hook", "A box"]);
  expect(kept[0]).toEqual({ ...done, text: "" });

  const many = Array.from({ length: 110 }, (_, at): Exchange => ({ prompt: `request ${at}`, parts: ["hook"], steps: [], text: "", error: "refused" }));
  expect(keptLog(many).length).toBe(100);
  expect(keptLog(many)[29]!.prompt).toBe("request 39");
});

test("what was kept comes back for the same person only, and text that is no log comes back as none", () => {
  const kept = keptLog([{ prompt: "A hook", parts: ["hook"], steps: [], text: "", result: { summary: "A hook.", check_first: [], seconds: 9 } }]);
  const text = JSON.stringify({ who: "a@example.test", exchanges: kept });
  expect(restoredLog(text, "a@example.test")).toEqual(kept);
  expect(restoredLog(text, "b@example.test")).toEqual([]);
  expect(restoredLog(null, "a@example.test")).toEqual([]);
  expect(restoredLog("not json", "a@example.test")).toEqual([]);
  expect(restoredLog(JSON.stringify({ who: "a@example.test", exchanges: [{ prompt: 1 }, "x"] }), "a@example.test")).toEqual([]);
});

test("a request still being built is kept as its words and its job, to be followed again from its first event", () => {
  const building: Exchange = { prompt: "Taller", job: "j1", parts: ["hook"], steps: [{ id: "t1", label: "Reading a part", state: "ok", summary: "" }], text: "half", doing: { label: "Thinking" } };
  const kept = keptLog([building]);
  expect(kept).toEqual([{ prompt: "Taller", job: "j1", parts: ["hook"], steps: [], text: "" }]);
  expect(restoredLog(JSON.stringify({ who: "a@example.test", exchanges: kept }), "a@example.test")).toEqual(kept);
  expect(keptLog([applied(building, { type: "stopped" })])[0]).not.toHaveProperty("job");
});

test("a log is somebody else's only when both addresses are known", () => {
  const log = (who: string) => JSON.stringify({ who, exchanges: [] });
  expect(whoseLog(log("a@example.test"), "a@example.test")).toBe("theirs");
  expect(whoseLog(log("a@example.test"), "b@example.test")).toBe("another");
  expect(whoseLog(log("a@example.test"), null)).toBe("unknown");
  expect(whoseLog(log(NO_ADDRESS), "a@example.test")).toBe("theirs");
  expect(whoseLog(null, "a@example.test")).toBe("theirs");
});

test("each part has its own conversation: the requests typed over it and the ones that wrote it", () => {
  const over = (part: string, prompt: string): Exchange => ({ prompt, parts: [part], steps: [], text: "", stopped: true });
  const wrote = applied(over("hook", "Now a sphere"), { type: "tool_done", id: "t1", ok: true, summary: "", project: "sphere" });
  const all = [over("hook", "A hook"), wrote, over("box", "A box")];
  const shown = (open: string | undefined) => ofPart(all, open).map((exchange) => exchange.prompt);
  expect(shown("hook")).toEqual(["A hook", "Now a sphere"]);
  expect(shown("sphere")).toEqual(["Now a sphere"]);
  expect(shown("part")).toEqual([]);
  expect(about(wrote, "sphere")).toBe(wrote);
});

test("a request with no part yet is shown while it is built, and an old one that never said is not", () => {
  const building: Exchange = { prompt: "A cup", parts: [], steps: [], text: "", doing: { label: "Starting" } };
  expect(ofPart([building], "hook")).toEqual([building]);
  const old = JSON.stringify({ who: "a@example.test", exchanges: [{ prompt: "Old", steps: [], text: "", stopped: true }] });
  expect(restoredLog(old, "a@example.test")).toEqual([]);
});

test("a conversation follows its part to a new name or folder, leaving a folder of the same name alone, and goes with it to the trash", () => {
  const exchange: Exchange = { prompt: "A hook", parts: ["Mounts/hook"], steps: [], text: "", stopped: true };
  expect(moved([exchange], "Mounts/hook", "Mounts/peg")[0].parts).toEqual(["Mounts/peg"]);
  expect(moved([exchange], "Mounts", undefined)).toEqual([exchange]);
  expect(moved([exchange], "Mounts/hook", undefined)).toEqual([]);
  expect(moved([exchange], "Mounts/hoo", undefined)).toEqual([exchange]);
});

test("a request takes along what was said about its part, with the question it may be answering", () => {
  const question = { text: "Is it fine to print this with supports?", options: ["Supports are fine", "No supports"] };
  const hook = applied({ prompt: "A hook", parts: ["hook"], steps: [], text: "" }, { type: "done", result: { project: "hook", summary: "A hook, 86 mm.", check_first: [], question, seconds: 9 } });
  const box: Exchange = { prompt: "A box", parts: ["box"], steps: [], text: "", stopped: true };
  const now: Exchange = { prompt: "No supports", parts: ["hook"], steps: [], text: "", doing: { label: "Starting" } };
  expect(recent([hook, box, now], "hook")).toEqual([
    { asked: "A hook", answered: "A hook, 86 mm. Is it fine to print this with supports? (Supports are fine / No supports)" },
  ]);
  expect(recent([hook, box, now], "part")).toEqual([]);
  expect(keptLog([hook])[0]!.result?.question).toEqual(question);
});

test("a question is answered over the part it is about, also after a rename, and one from another device goes along", () => {
  const question = { text: "How thick is your door?", options: ["35 mm", "40 mm"] };
  const over: Exchange = { prompt: "", parts: ["bracket"], steps: [], text: "" };
  const made = applied(over, { type: "done", result: { project: "door-hook", summary: "A hook.", check_first: [], question, seconds: 9 } });
  expect(asksAbout(made, "door-hook")).toBe(true);
  expect(asksAbout(made, "bracket")).toBe(false);
  expect(asksAbout(moved([made], "door-hook", "robe-hook")[0]!, "robe-hook")).toBe(true);
  expect(asksAbout(applied(over, { type: "done", result: { project: null, summary: "It fits.", check_first: [], question, seconds: 9 } }), "bracket")).toBe(true);
  expect(recent([made], "door-hook")[0]!.asked).toBe("(asked from another device)");
});
