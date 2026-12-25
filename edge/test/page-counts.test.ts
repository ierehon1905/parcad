/** What parcad.dev's pages may add to its daily totals, and what they may not. */

import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { placeOf } from "../client/counter";
import type { Env } from "../src/env";
import { countPage, readReport } from "../src/page-counts";

/** D1 is SQLite: the same statements, run on the migration's own table. */
function table() {
  const db = new Database(":memory:");
  db.run(readFileSync(new URL("../migrations/0001_page_counts.sql", import.meta.url), "utf8"));
  const prepare = (sql: string) => ({ bind: (...values: string[]) => ({ run: () => db.query(sql).run(...values) }) });
  const batch = async (all: { run(): unknown }[]) => all.map((one) => one.run());
  const rows = () => db.query("SELECT day, surface, step, times FROM page_counts ORDER BY step").all();
  return { env: { COUNTS: { prepare, batch } } as unknown as Env, rows };
}

const BROWSER = "Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/18.5 Safari/605.1.15";
const NOON = Date.UTC(2026, 11, 25, 12);

const posted = (body: string, headers: Record<string, string> = {}) =>
  new Request("https://parcad.dev/counted", { method: "POST", body, headers: { "user-agent": BROWSER, "sec-fetch-site": "same-origin", ...headers } });

test("a report adds one to each of its names, for the day", async () => {
  const { env, rows } = table();
  const report = JSON.stringify({ on: "web", steps: ["opened", "built", "built"] });
  expect((await countPage(posted(report), env, NOON)).status).toBe(204);
  await countPage(posted(JSON.stringify({ on: "web", steps: ["opened"] })), env, NOON);
  expect(rows()).toEqual([
    { day: "2026-12-25", surface: "web", step: "built", times: 1 },
    { day: "2026-12-25", surface: "web", step: "opened", times: 2 },
  ]);
});

test("a day's totals are gone after two years", async () => {
  const { env, rows } = table();
  const report = JSON.stringify({ on: "site", steps: ["opened"] });
  await countPage(posted(report), env, Date.UTC(2024, 11, 24));
  await countPage(posted(report), env, Date.UTC(2024, 11, 26));
  await countPage(posted(report), env, NOON);
  expect(rows().map((row) => (row as { day: string }).day)).toEqual(["2024-12-26", "2026-12-25"]);
});

test("only the list's names are kept, and only on the page they belong to", async () => {
  const { env, rows } = table();
  await countPage(posted(JSON.stringify({ on: "site", steps: ["someone@example.com", "exported_3mf", "to_claude"] })), env, NOON);
  expect(rows()).toEqual([{ day: "2026-12-25", surface: "site", step: "to_claude", times: 1 }]);
  expect(readReport(JSON.stringify({ on: "toString", steps: ["opened"] }))).toBeNull();
  for (const broken of ["", "null", "[]", '{"on":"site"}', '{"on":"site","steps":"opened"}']) expect(readReport(broken)).toBeNull();
});

test("a browser that asks not to be tracked is answered and not counted, and so is a crawler", async () => {
  const { env, rows } = table();
  const report = JSON.stringify({ on: "site", steps: ["opened"] });
  for (const headers of [{ "sec-gpc": "1" }, { dnt: "1" }, { "user-agent": "Mozilla/5.0 (compatible; Googlebot/2.1)" }, { "user-agent": "Mozilla/5.0 HeadlessChrome/143" }]) {
    expect((await countPage(posted(report, headers), env, NOON)).status).toBe(204);
  }
  expect(rows()).toEqual([]);
});

test("another site's page, a long body and a plain visit add nothing", async () => {
  const { env, rows } = table();
  const report = JSON.stringify({ on: "site", steps: ["opened"] });
  expect((await countPage(posted(report, { "sec-fetch-site": "cross-site" }), env, NOON)).status).toBe(403);
  expect((await countPage(posted(report.padEnd(3000)), env, NOON)).status).toBe(413);
  expect((await countPage(posted("opened"), env, NOON)).status).toBe(400);
  expect((await countPage(new Request("https://parcad.dev/counted"), env, NOON)).status).toBe(405);
  expect(rows()).toEqual([]);
});

test("a server with no table for them answers as if it had counted", async () => {
  expect((await countPage(posted(JSON.stringify({ on: "site", steps: ["opened"] })), {} as Env, NOON)).status).toBe(204);
});

test("a referrer becomes a kind of place, never an address", () => {
  const places = {
    "": "from_nowhere",
    "android-app://com.google.android.gm": "from_elsewhere",
    "https://chatgpt.com/": "from_ai_chat",
    "https://gemini.google.com/app": "from_ai_chat",
    "https://www.google.es/": "from_search",
    "https://mail.google.com/": "from_elsewhere",
    "https://t.co/abc": "from_social",
    "https://old.reddit.com/r/cad": "from_social",
    "https://www.youtube.com/watch?v=1": "from_video",
    "https://github.com/ierehon1905/parcad": "from_github",
    "https://notgithub.com/": "from_elsewhere",
  } as const;
  for (const [referrer, place] of Object.entries(places)) expect([referrer, placeOf(referrer)]).toEqual([referrer, place]);
  expect(placeOf("https://parcad.dev/claude/")).toBeUndefined();
  expect(placeOf("https://mcp.parcad.dev/")).toBeUndefined();
});
