/** What the operator's own Workers send through this one, and the sign-ins an alert is read from. */

import { Database } from "bun:sqlite";
import { afterAll, beforeEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { BadAddress, sendCode } from "../src/accounts";
import { countSignIn } from "../src/counts";
import type { Env } from "../src/env";
import { toDeveloper } from "../src/feedback";
import { NoAddress, verifiedEmail } from "../src/providers";
import "./workers";

const { pages } = await import("../src/signin");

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

/** The totals' own table, and what it holds of sign-ins. */
function totals() {
  const db = new Database(":memory:");
  db.run(readFileSync(new URL("../migrations/0001_page_counts.sql", import.meta.url), "utf8"));
  const COUNTS = { prepare: (sql: string) => ({ bind: (...values: string[]) => ({ run: async () => db.query(sql).run(...values) }) }) };
  const counted = () => Object.fromEntries((db.query("SELECT step, times FROM page_counts WHERE surface = 'sign_in'").all() as { step: string; times: number }[]).map(({ step, times }) => [step, times]));
  return { db, COUNTS, counted };
}

/** `run` with the outside world answering by address. */
async function outside<T>(answers: Record<string, () => Response>, run: () => Promise<T>): Promise<T> {
  const real = globalThis.fetch;
  globalThis.fetch = (async (input: string | URL | Request) => answers[String(input)]!()) as unknown as typeof fetch;
  try {
    return await run();
  } finally {
    globalThis.fetch = real;
  }
}

test("a sign-in is counted by its way and how it ended, and a count that fails stops nothing", async () => {
  const { db, COUNTS } = totals();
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

test("GitHub that does not answer is broken, and an account with no verified address is not", async () => {
  const github = { ...env, GITHUB_CLIENT_ID: "id", GITHUB_CLIENT_SECRET: "secret" } as Env;
  const token = () => Response.json({ access_token: "t" });
  const asking = (emails: () => Response) =>
    outside({ "https://github.com/login/oauth/access_token": token, "https://api.github.com/user/emails": emails }, () =>
      verifiedEmail(github, "github", "code", "verifier").catch((error: Error) => error));
  expect(await asking(() => Response.json([]))).toBeInstanceOf(NoAddress);
  const away = await asking(() => new Response(null, { status: 503 }));
  expect(away).toBeInstanceOf(Error);
  expect(away).not.toBeInstanceOf(NoAddress);
});

test("a mail service that is down is counted as the way in it is, and an address it does not take is not", async () => {
  const { COUNTS, counted } = totals();
  const kept = new Map<string, string>();
  const signing = {
    ...env, COUNTS, RESEND_API_KEY: "re", MAIL_FROM: "x",
    ACCOUNTS: { get: async (key: string) => kept.get(key) ?? null, put: async (key: string, value: string) => void kept.set(key, value) },
    OAUTH_PROVIDER: {
      approveConsent: async () => ({ request: { redirectUri: "https://chat.example/back" }, headers: new Headers() }),
      beginUpstream: async () => ({ state: "s", headers: new Headers() }),
    },
  } as unknown as Env;
  const asks = (email: string, status: number) =>
    outside({ "https://api.resend.com/emails": () => new Response(null, { status }) }, () =>
      pages(new Request("https://mcp.example/authorize", { method: "POST", body: new URLSearchParams({ handle: "h", method: "email", email }) }), signing));
  expect((await asks("one@example.test", 200)).status).toBe(200);
  expect((await asks("two@example.test", 422)).status).toBe(400);
  expect(counted()).toEqual({});
  expect((await asks("three@example.test", 503)).status).toBe(502);
  expect(counted()).toEqual({ failed_email: 1 });
});

test("a code goes through Cloudflare, and through Resend only when Cloudflare would not take it, which is counted", async () => {
  const { COUNTS, counted } = totals();
  const sent: { from: unknown; to: unknown; subject: string }[] = [];
  let refusal: string | null = null;
  const EMAIL = {
    send: async (mail: (typeof sent)[number]) => {
      if (refusal) throw Object.assign(new Error("no"), { code: refusal });
      sent.push(mail);
      return { messageId: "m" };
    },
  };
  const signing = { ...env, COUNTS, EMAIL, MAIL_FROM: "ParCAD <sign-in@example.test>", ACCOUNTS: { get: async () => null, put: async () => undefined } } as unknown as Env;
  let resent = 0;
  const code = (to: Env) =>
    outside({ "https://api.resend.com/emails": () => (resent++, new Response(null, { status: 200 })) }, () =>
      sendCode(to, "one@example.test", "s", "/", "").then(() => null, (error: Error) => error));
  const both = { ...signing, RESEND_API_KEY: "re" } as Env;
  expect(await code(both)).toBeNull();
  expect(sent.map(({ from, to }) => ({ from, to }))).toEqual([{ from: { name: "ParCAD", email: "sign-in@example.test" }, to: "one@example.test" }]);
  expect(resent).toBe(0);
  refusal = "E_DAILY_LIMIT_EXCEEDED";
  expect(await code(both)).toBeNull();
  expect(resent).toBe(1);
  expect(counted()).toEqual({ resent_email: 1 });
  expect(await code(signing)).not.toBeInstanceOf(BadAddress);
  expect(await code(signing)).toBeInstanceOf(Error);
  refusal = "E_RECIPIENT_SUPPRESSED";
  expect(await code(both)).toBeNull();
  expect(counted()).toEqual({ resent_email: 1 });
  expect(await code(signing)).toBeInstanceOf(BadAddress);
});
