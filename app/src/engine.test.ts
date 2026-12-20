/**
 * The window's build cycle with a host that answers when it is told to: what
 * a press on the variant switch, an edit and an export do to each other while
 * a build is on its way.
 */

import { afterAll, afterEach, beforeAll, beforeEach, expect, test } from "bun:test";
import { EditorState, type TransactionSpec } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type * as Engine from "./engine";
import type * as State from "./state";
import type * as Sweep from "./variant-sweep";

type Asked = { command: string; args: Record<string, unknown>; answer: (value: unknown) => void; refuse: (why: string) => void };

const SOURCE = 'const p = partParams({ h: 10 }, { variants: { usual: {}, tall: { h: 30 } } });\nreturn box(5, 5, p.h);';

let engine: typeof Engine;
let S: typeof State;
let variants: typeof Sweep;
const asked: Asked[] = [];
type Push = { name: string; script: string; base: number | null };
/** The host's session, for a test that has one; null is what every push is answered otherwise. */
let session: ((push: Push) => unknown) | undefined;
const page = globalThis as { window?: unknown; location?: unknown };

const heightOf = (graph: unknown) => (graph as { nodes: { size: { z: number } }[] }).nodes[0].size.z;
const evaluated = (graph: unknown) => ({
  positions: [], normals: [], indices: [], face_ids: [], face_runs: [], faces: [], edges: [],
  snapshot: { size: [5, 5, heightOf(graph)], bounds_min: [0, 0, 0], bounds_max: [5, 5, heightOf(graph)], bodies: 1, volume_mm3: 1, kernel_ms: 1 },
});

/** Every call the window has made of the host so far that has not been answered. */
async function waitFor(command: string): Promise<Asked> {
  for (let tries = 0; tries < 200; tries++) {
    const at = asked.findIndex((call) => call.command === command);
    if (at >= 0) return asked.splice(at, 1)[0];
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error(`the window never asked for ${command}; it is waiting on ${asked.map((call) => call.command).join(", ") || "nothing"}`);
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 30));

function type(source: string) {
  S.editorRef.current = { state: EditorState.create({ doc: source }) } as EditorView;
}

/** An editor that takes edits, as the real one does. */
function editable(source: string) {
  const view = {
    state: EditorState.create({ doc: source }),
    dispatch(change: TransactionSpec) {
      view.state = view.state.update(change).state;
      S.docSource.value = view.state.doc.toString();
      engine.schedule();
    },
  };
  S.editorRef.current = view as unknown as EditorView;
  S.docSource.value = source;
  S.savedSource.value = source;
  return view;
}

beforeAll(async () => {
  page.location = { search: "", hash: "", origin: "tauri://localhost" };
  page.window = Object.assign(Object.create(globalThis), {
    __TAURI_INTERNALS__: {
      invoke: (command: string, args: Record<string, unknown>) => {
        if (command === "push_session") return Promise.resolve(session?.(args as unknown as Push) ?? null);
        if (command === "report_shown") return Promise.resolve(null);
        return new Promise((answer, refuse) => asked.push({ command, args, answer, refuse }));
      },
      transformCallback: () => 0,
    },
  });
  engine = await import("./engine");
  S = await import("./state");
  variants = await import("./variant-sweep");
});

afterAll(() => {
  variants.forgetPart();
  delete page.window;
  delete page.location;
});

beforeEach(async () => {
  asked.length = 0;
  session = undefined;
  variants.forgetPart();
  S.openPath.value = "stand";
  type(SOURCE);
  void engine.run();
  const first = await waitFor("evaluate");
  first.answer(evaluated(first.args.graph));
  await settled();
  expect(S.lastVariant.value).toEqual({ name: "usual", opens: true });
});

/** Let every build under way or waiting on the debounce finish, so the next test starts with a quiet window. */
afterEach(async () => {
  for (let quiet = 0; quiet < 3; quiet++) {
    await new Promise((resolve) => setTimeout(resolve, 60));
    for (const call of asked.splice(0).filter(({ command }) => command === "evaluate")) {
      call.answer(evaluated(call.args.graph));
      quiet = -1;
    }
  }
});

/** Export now, and say which geometry went out under which variant's name. */
async function exported() {
  const done = engine.runExport("step");
  const { args, answer } = await waitFor("export_step");
  answer("/parts/stand.step");
  await done;
  return { height: heightOf(args.graph), variant: args.variant };
}

test("an export made while another variant builds is the one on screen, under its own name", async () => {
  engine.showVariant("tall");
  const tall = await waitFor("evaluate");
  expect(variants.shown.value).toBe("tall");
  expect(await exported()).toEqual({ height: 10, variant: undefined });
  expect(S.status.value.text).toBe("exported /parts/stand.step, which is usual: tall is not on screen yet");

  tall.answer(evaluated(tall.args.graph));
  await settled();
  expect(await exported()).toEqual({ height: 30, variant: "tall" });

  // And back: the tall one is still on screen, and still called tall.
  engine.showVariant("usual");
  const usual = await waitFor("evaluate");
  expect(await exported()).toEqual({ height: 30, variant: "tall" });
  usual.answer(evaluated(usual.args.graph));
});

test("an export after a variant failed to build is the one still on screen", async () => {
  engine.showVariant("tall");
  (await waitFor("evaluate")).refuse("node 0 (box): no");
  await settled();
  expect(S.status.value.text).toBe("failed · showing usual, the last that built");
  expect("error" in (variants.known.value.get("tall") ?? {})).toBe(true);
  expect(await exported()).toEqual({ height: 10, variant: undefined });
});

test("an edit forgets every mark as it is typed, also when a variant is pressed before it is built", async () => {
  expect(variants.known.value.has("usual")).toBe(true);
  type(SOURCE.replace("h: 10", "h: 12"));
  engine.schedule();
  expect(variants.known.value.size).toBe(0);
  engine.showVariant("tall");
  const tall = await waitFor("evaluate");
  expect(variants.known.value.size).toBe(0);
  tall.answer(evaluated(tall.args.graph));
  await settled();
  expect([...variants.known.value.keys()]).toEqual(["tall"]);
});

test("what an edit overtook is not kept as a mark of the new text", async () => {
  engine.showVariant("tall");
  const tall = await waitFor("evaluate");
  type(SOURCE.replace("h: 30", "h: 31"));
  engine.schedule();
  tall.answer(evaluated(tall.args.graph));
  await settled();
  expect(variants.known.value.size).toBe(0);
});

test("a typo in an importPart leaves the variant on screen chosen", async () => {
  engine.showVariant("tall");
  const tall = await waitFor("evaluate");
  tall.answer(evaluated(tall.args.graph));
  await settled();
  type(SOURCE.replace("return box", 'return importPart("lid", { variant: "tal" }) && box'));
  engine.schedule();
  (await waitFor("read_project")).answer({ script: "partParams({ a: 1 }, { variants: { tall: { a: 2 } } });\nreturn box(1, 1, 1);", files: {} });
  await settled();
  expect(S.errorText.value).toContain('lid has no variant "tal"');
  expect(variants.chosen.value).toBe("tall");
});

test("an edit saved while the session was on another part reaches the part on screen", async () => {
  const view = editable(SOURCE);
  const settling = engine.settleSaved();
  (await waitFor("read_project")).answer({ script: SOURCE.replace("5, 5", "8, 8"), files: {} });
  await settling;
  expect(view.state.doc.toString()).toContain("box(8, 8, p.h)");
  expect(S.isDirty.value).toBe(false);
});

test("what a person typed while the host was asked is not written over by what it had saved", async () => {
  const view = editable(SOURCE);
  const settling = engine.settleSaved();
  const read = await waitFor("read_project");
  view.dispatch({ changes: { from: 0, insert: "// mine\n" } });
  read.answer({ script: SOURCE.replace("5, 5", "8, 8"), files: {} });
  await settling;
  expect(view.state.doc.toString()).toBe(`// mine\n${SOURCE}`);
  expect(S.isDirty.value).toBe(true);
});

test("of two reads of the saved part that overlap, the newer text ends on screen", async () => {
  const view = editable(SOURCE);
  const first = engine.settleSaved();
  const early = await waitFor("read_project");
  const second = engine.settleSaved();
  const late = await waitFor("read_project");
  early.answer({ script: SOURCE.replace("5, 5", "8, 8"), files: {} });
  await first;
  late.answer({ script: SOURCE.replace("5, 5", "9, 9"), files: {} });
  (await waitFor("read_project")).answer({ script: SOURCE.replace("5, 5", "9, 9"), files: {} });
  await second;
  expect(view.state.doc.toString()).toContain("box(9, 9, p.h)");
  expect(S.isDirty.value).toBe(false);
});

test("a request about the part on screen puts the session on that part first", async () => {
  editable(SOURCE);
  const pushed: Push[] = [];
  session = (push) => (pushed.push(push), { ...push, revision: 7, origin: "window" });
  const holding = engine.holdOpenPart();
  (await waitFor("read_project")).answer({ script: SOURCE, files: {} });
  expect(await holding).toBe("stand");
  expect(pushed).toMatchObject([{ name: "stand", script: SOURCE, base: null }]);
});

test("a part opened here is put on the session that moved on while this window was not listening", async () => {
  editable(SOURCE);
  let on = { name: "laptop", script: "return box(1, 1, 1);", revision: 40 };
  session = (push) => {
    if (push.base !== null && push.base >= on.revision) on = { name: push.name, script: push.script, revision: on.revision + 1 };
    return on;
  };
  engine.openProject("hook");
  (await waitFor("read_project")).answer({ script: "return box(2, 2, 2);", files: {} });
  (await waitFor("evaluate")).answer(evaluated({ nodes: [{ size: { z: 2 } }] }));
  expect(on).toMatchObject({ name: "hook", script: "return box(2, 2, 2);" });
});
