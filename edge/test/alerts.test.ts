/** What the operator's own Workers send through this one, and the sign-ins an alert is read from. */

import { Database } from "bun:sqlite";
import { afterAll, beforeEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { countSignIn } from "../src/counts";
import type { Env } from "../src/env";
import { toDeveloper } from "../src/feedback";

const arrived: Record<string, unknown>[] = [];
const telegram = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  async fetch(request) {
    arrived.push((await request.json()) as Record<string, unknown>);
    return Response.json({ ok: true });
  },
});
const env = {
  PUBLIC_HOST: "http://127.0.0.1:1",
  TELEGRAM_BOT_TOKEN: "bot",
  TELEGRAM_CHAT_ID: "chat",
  TEST_TELEGRAM_API: `http://127.0.0.1:${telegram.port}`,
} as unknown as Env;

beforeEach(() => void (arrived.length = 0));
afterAll(() => void telegram.stop(true));

test("a message rings and carries no button unless it is told to", async () => {
  const button = { text: "Разобрать с Claude", url: "https://claude.ai/code/new?q=look" };
  expect(await toDeveloper(env, "plain")).toBe(true);
  expect(await toDeveloper(env, "both", { quiet: true, button })).toBe(true);
  const bare = { chat_id: "chat", link_preview_options: { is_disabled: true } };
  expect(arrived).toEqual([
    { ...bare, text: "plain" },
    { ...bare, text: "both", disable_notification: true, reply_markup: { inline_keyboard: [[button]] } },
  ]);
});

test("a sign-in is counted by its way and how it ended, and a count that fails stops nothing", async () => {
  const db = new Database(":memory:");
  db.run(readFileSync(new URL("../migrations/0001_page_counts.sql", import.meta.url), "utf8"));
  const COUNTS = { prepare: (sql: string) => ({ bind: (...values: string[]) => ({ run: async () => db.query(sql).run(...values) }) }) };
  const noon = Date.UTC(2026, 11, 27, 12);
  const counting = { ...env, COUNTS } as unknown as Env;
  await countSignIn(counting, "google", "done", noon);
  await countSignIn(counting, "google", "failed", noon);
  await countSignIn(counting, "google", "failed", noon);
  expect(db.query("SELECT * FROM page_counts ORDER BY step").all()).toEqual([
    { day: "2026-12-27", surface: "sign_in", step: "done_google", times: 1 },
    { day: "2026-12-27", surface: "sign_in", step: "failed_google", times: 2 },
  ]);

  const broken = { prepare: () => ({ bind: () => ({ run: () => Promise.reject(new Error("D1 is away")) }) }) };
  await countSignIn({ ...env, COUNTS: broken } as unknown as Env, "email", "failed", noon);
  await countSignIn(env, "email", "failed", noon);
});
