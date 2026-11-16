import { describe, expect, test } from "bun:test";

import { askedFor, toDraw } from "./source";

describe("the viewer draws the part its call named", () => {
  test("open_project's reply names the project", () => {
    const asked = askedFor({ name: "spur-gears" });
    expect(toDraw({ name: "spur-gears", script_chars: 120 } as { name: string }, asked)).toEqual({ project: "spur-gears" });
  });

  test("open_project's script, when asked for, is drawn as sent", () => {
    expect(toDraw({ name: "knob", script: "return box(1, 1, 1);" }, askedFor({ name: "knob", script: true }))).toEqual({
      script: "return box(1, 1, 1);",
    });
  });

  test("a reply reloaded without its structured half falls back to the project asked for", () => {
    expect(toDraw(undefined, askedFor({ name: "spur-gears" }))).toEqual({ project: "spur-gears" });
  });

  test("an export draws the script it was asked to write, not anything its reply names", () => {
    const asked = askedFor({ script: "return cylinder(15, 16);", format: "3mf", filename: "knob.3mf" });
    expect(asked?.exported).toBe(true);
    expect(toDraw({ path: ".exports/knob.3mf" } as object, asked)).toEqual({ script: "return cylinder(15, 16);" });
  });

  test("an export of a saved part carries its edits and its one body", () => {
    const edits = [{ old: "const h = 16;", new: "const h = 21;" }];
    const asked = askedFor({ project: "knurled-knob", edits, body: "lid", format: "stl" });
    expect(toDraw(undefined, asked)).toEqual({ project: "knurled-knob", edits, body: "lid" });
  });

  test("no edits and no body are left out of what the viewer asks for", () => {
    expect(askedFor({ project: "knurled-knob", edits: [], format: "step" })?.source).toEqual({ project: "knurled-knob" });
  });

  test("a call that names no part asks for none", () => {
    expect(askedFor({ format: "3mf" })).toBeUndefined();
    expect(askedFor(undefined)).toBeUndefined();
  });
});
