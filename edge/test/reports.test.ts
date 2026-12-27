import { afterAll, beforeEach, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import type { Env } from "../src/env";
import { isShared, REASONS, REPORTS_PER_HOUR, sharedPart } from "../src/reports";

const SITE = "https://parcad.dev";
const SLUG = "twisted-vase-7hq2mk9xw4dn";
const STOPPED = "old-clip-7hq2mk9xw4dz";

/** The host as far as these paths reach it: one part that is shared and one that is not any more. */
const asked: { url: string; headers: Headers }[] = [];
const host = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  fetch(request) {
    asked.push({ url: request.url, headers: new Headers(request.headers) });
    const { pathname } = new URL(request.url);
    if (pathname.startsWith(`/p/${STOPPED}`)) return new Response("no longer shared", { status: 410 });
    if (pathname === "/p/moved-7hq2mk9xw4dn") return new Response(null, { status: 308, headers: { location: `/p/${SLUG}` } });
    return new Response(`page ${pathname}`, { headers: { "cache-control": "no-cache" } });
  },
});
let telegramUp = true;
const arrived: string[] = [];
const telegram = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  async fetch(request) {
    if (!telegramUp) return new Response(null, { status: 503 });
    arrived.push(((await request.json()) as { text: string }).text);
    return Response.json({ ok: true });
  },
});
let kept = new Map<string, string>();
const env = {
  PUBLIC_HOST: "http://127.0.0.1:1",
  ORIGIN: `http://127.0.0.1:${host.port}`,
  TELEGRAM_BOT_TOKEN: "bot",
  TELEGRAM_CHAT_ID: "chat",
  TEST_TELEGRAM_API: `http://127.0.0.1:${telegram.port}`,
  ACCOUNTS: { get: async (key: string) => kept.get(key) ?? null, put: async (key: string, value: string) => void kept.set(key, value) },
} as unknown as Env;

beforeEach(() => {
  asked.length = 0;
  arrived.length = 0;
  kept = new Map();
  telegramUp = true;
});
afterAll(() => {
  host.stop(true);
  telegram.stop(true);
});

function send(slug: string, fields: Record<string, string>, headers: Record<string, string> = { "sec-fetch-site": "same-origin" }) {
  const body = new URLSearchParams(fields).toString();
  return sharedPart(
    new Request(`${SITE}/p/${slug}/report`, {
      method: "POST",
      body,
      headers: { "content-type": "application/x-www-form-urlencoded", "content-length": String(body.length), ...headers },
    }),
    env,
  );
}
const COPIED = { reason: "copied", details: "This is my vase, from my shop.", contact: "ann@example.test" };

test("a page goes to the host with nothing of the visitor on it", async () => {
  const answer = await sharedPart(
    new Request(`${SITE}/p/${SLUG}/part.json?v=1`, {
      headers: { cookie: "a=b", authorization: "Bearer x", "cf-connecting-ip": "203.0.113.9", "user-agent": "me", referer: "https://chat.example", "if-none-match": '"v1"' },
    }),
    env,
  );
  expect(await answer.text()).toBe(`page /p/${SLUG}/part.json`);
  const [request] = asked;
  expect(new URL(request.url).search).toBe("?v=1");
  expect(request.headers.get("if-none-match")).toBe('"v1"');
  for (const name of ["cookie", "authorization", "cf-connecting-ip", "referer"]) expect(request.headers.get(name), name).toBeNull();
  expect(request.headers.get("user-agent")).not.toBe("me");
});

test("an address that moved is the browser's to follow, and a closed link is answered as the host does", async () => {
  const moved = await sharedPart(new Request(`${SITE}/p/moved-7hq2mk9xw4dn`), env);
  expect([moved.status, moved.headers.get("location")]).toEqual([308, `/p/${SLUG}`]);
  expect((await sharedPart(new Request(`${SITE}/p/${STOPPED}`), env)).status).toBe(410);
});

test("a report reaches the developer with the way to take the part down", async () => {
  const answer = await send(SLUG, COPIED);
  expect([answer.status, answer.headers.get("location")]).toEqual([303, `/p/${SLUG}/reported`]);
  expect(arrived).toHaveLength(1);
  for (const said of [`${SITE}/p/${SLUG}`, "It copies someone's work", COPIED.details, "Answer to: ann@example.test", `take-down /data/tenants ${SLUG} --why`]) {
    expect(arrived[0]).toContain(said);
  }
});

test("a report of a part nobody can open is answered by that part's page", async () => {
  expect((await send(STOPPED, COPIED)).status).toBe(410);
  expect(arrived).toHaveLength(0);
});

test("what the page would not have sent is not passed on", async () => {
  expect((await send(SLUG, { reason: "copied", details: "  " })).status).toBe(400);
  expect((await send(SLUG, { reason: "constructor", details: "x" })).status).toBe(400);
  expect((await send(SLUG, COPIED, { "sec-fetch-site": "cross-site" })).status).toBe(403);
  expect((await send("$(reboot)", COPIED)).status).toBe(405);
  expect((await sharedPart(new Request(`${SITE}/p/${SLUG}`, { method: "POST" }), env)).status).toBe(405);
  expect(arrived).toHaveLength(0);
});

test("a report that did not arrive says so", async () => {
  telegramUp = false;
  const answer = await send(SLUG, COPIED);
  expect([answer.status, await answer.text()]).toEqual([503, `page /p/${SLUG}/not-reported`]);
});

test("a flood stops at the hour's reports", async () => {
  for (let sent = 0; sent < REPORTS_PER_HOUR; sent++) expect((await send(SLUG, COPIED)).status).toBe(303);
  expect((await send(SLUG, COPIED)).status).toBe(503);
  expect(arrived).toHaveLength(REPORTS_PER_HOUR);
});

test("the form offers the reasons this file names", () => {
  const form = readFileSync(join(import.meta.dir, "../../crates/parcad-host/src/shared_page.rs"), "utf8");
  const offered = [...form.slice(form.indexOf("pub const REASONS")).split("];")[0].matchAll(/\("(\w+)", /g)].map(([, value]) => value);
  expect(offered).toEqual(Object.keys(REASONS));
});

test("only the shared parts' paths are theirs", () => {
  expect(["/p/abc", "/p/-/shared.js"].every(isShared)).toBe(true);
  expect(["/", "/p", "/privacy", "/mcp"].some(isShared)).toBe(false);
});
