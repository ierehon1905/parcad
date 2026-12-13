import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { FONT_FILE, TABLE_FILE, generate } from "../fonts/glyph-table";

test("glyphs.ts is what the generator writes from the font beside it", () => {
  const fresh = generate(readFileSync(FONT_FILE));
  const kept = readFileSync(TABLE_FILE, "utf8");
  // One message rather than a 150 KB diff: the fix is always the same command.
  if (fresh !== kept) throw new Error("app/src/glyphs.ts is stale: run `bun app/fonts/glyph-table.ts`");
  expect(fresh).toBe(kept);
  // A second of work alone, several under the gate's three parallel lanes.
}, 30_000);
