import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { runPart, type PartSource, type RunRequest } from "./part-run";

const EXAMPLES = join(import.meta.dir, "../../examples");

const request = (source: string, more: Partial<RunRequest> = {}): RunRequest => ({
  source,
  executable: source,
  files: {},
  variant: undefined,
  parts: [],
  fonts: [],
  ...more,
});

/** As the window does it: what a run stopped at is fetched, and it runs again. */
function built(source: string) {
  const parts: [string, PartSource][] = [];
  for (;;) {
    const reply = runPart(request(source, { parts }));
    if (!("wantsPart" in reply)) return reply;
    parts.push([reply.wantsPart, { source: readFileSync(join(EXAMPLES, `${reply.wantsPart}.js`), "utf8"), files: {} }]);
  }
}

test("what a run answers is plain data, so it is the same from a worker", () => {
  const examples = readdirSync(EXAMPLES).filter((file) => file.endsWith(".js"));
  expect(examples.length).toBeGreaterThan(10);
  for (const file of examples) {
    const reply = built(readFileSync(join(EXAMPLES, file), "utf8"));
    expect(reply, file).toHaveProperty("built");
    expect(structuredClone(reply), file).toEqual(reply);
    // The host is sent the graph as JSON, and a copy must not lose what JSON would have kept.
    expect(JSON.stringify(structuredClone(reply)), file).toBe(JSON.stringify(reply));
  }
});

test("a run stops at a part or a font it was not given, and names it", () => {
  expect(runPart(request(`return importPart("lid");`))).toEqual({ wantsPart: "lid" });
  const wants = runPart(request(`return text("Hi", 8, 1, { font: "brand.ttf" });`));
  expect(wants).toEqual({ wantsFont: { file: "brand.ttf", part: undefined, characters: expect.any(String) } });
});

test("a failure names its line, and the module it is in", () => {
  expect(runPart(request(`const a = 1;\nnope();\nreturn box(1, 1, 1);`))).toEqual({ failed: expect.stringContaining("at line 2"), file: undefined });
  const files = { "lib.js": `export const wide = 4;\nthrow new Error("not ready");` };
  const inModule = runPart(request(`import { wide } from "./lib.js";\nreturn box(wide, 1, 1);`, { files }));
  expect(inModule).toEqual({ failed: expect.stringContaining("not ready"), file: "lib.js" });
});

test("one run leaves nothing behind for the next", () => {
  runPart(request(`note("wall", 2);\nnope();`));
  const reply = runPart(request(`return box(1, 1, 1);`));
  expect("built" in reply && reply.built.notes).toBeUndefined();
});
