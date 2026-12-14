import { describe, expect, test } from "bun:test";

import { projectSourceOf, sourceOf } from "./projects";

describe("a project's digest", () => {
  test("is its script's alone for one file, and covers every file of several", async () => {
    const script = "return box(1, 1, 1);";
    expect(await projectSourceOf(script, {})).toBe(await sourceOf(script));
    // The digest `service::project_sha256` gives the same files, held to it by projects.rs's test.
    const several = await projectSourceOf('import { W } from "./lib.js";\nreturn box(W, 1, 1);', { "lib.js": "export const W = 40;\n" });
    expect(several).not.toBe(await sourceOf('import { W } from "./lib.js";\nreturn box(W, 1, 1);'));
    // service::project_sha256's own value for these files, which projects.rs's test holds too.
    expect(several).toBe("fb88cc94a0ab");
  });
});
