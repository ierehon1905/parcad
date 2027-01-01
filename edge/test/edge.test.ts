/**
 * The edge under `wrangler dev` in front of a real `parcad serve --hosted`,
 * driven as an MCP client would: discovery, registration, sign-in, the code
 * for a token, and `/mcp` with it — plus a visitor listing the tools with no
 * token at all, the host's own static token, an
 * address nobody listed (sign-up is open), a sign-in by emailed code, one
 * through ChatGPT against a mock of OpenAI's sign-in, and the reviewer's
 * access code, which the last tests rotate and then delete by restarting the edge,
 * and the token OpenAI's portal checks the domain with.
 *
 * Needs a parcad built with the edge flags: PARCAD_BIN, or the repository's
 * target/debug/parcad (`cargo build -p parcad-cli`).
 */

import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Subprocess } from "bun";
import { createHmac } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { REVIEWER_PREFIX, WRONG_PER_HOUR } from "../src/access";
import { allowed } from "../src/accounts";
import type { Env } from "../src/env";
import { escape } from "../src/pages";
import { configured } from "../src/providers";
import { LANGUAGES } from "../src/words";
import { PATH as SECURITY_TXT, problem } from "../../tools/security-txt";
import { mockOpenAI } from "./openai-mock";

/** A port the system says is free: one picked at random can belong to another checkout's server, and the tests then talk to that. */
function freePort(): number {
  const held = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response() });
  const { port } = held;
  held.stop(true);
  return port!;
}

const EDGE_PORT = freePort();
const HOST_PORT = freePort();
const EDGE = `http://127.0.0.1:${EDGE_PORT}`;
const HOST = `http://127.0.0.1:${HOST_PORT}`;
const ALLOWED = "allowed@example.test";
const REDIRECT = "http://127.0.0.1:9/callback";
const BIN = process.env.PARCAD_BIN ?? resolve(import.meta.dir, "../../target/debug/parcad");
const CHATGPT_ID = "oaiapp_edge_test";
const ACCESS_CODE = "edge-test-access-code-one";
const ROTATED_CODE = "edge-test-access-code-two";
const OPENAI_CHALLENGE = "edge-test-openai-challenge-token";

const dir = mkdtempSync(join(tmpdir(), "parcad-edge-"));
let host: Subprocess;
let edge: Subprocess;
let edgeLog = "";
let staticToken = "";
let writerToken = "";
let openai: Awaited<ReturnType<typeof mockOpenAI>>;
let edgeVars: Record<string, string> = {};
/** Telegram's Bot API as far as the edge calls it: what the bot was told to send, and whether the API is up. */
let telegram: ReturnType<typeof Bun.serve>;
let telegramUp = true;
const BOT_TOKEN = "4242:edge-test-bot-token";
const CHAT = "777";
const arrived: { path: string; chat_id: string; text: string; link_preview_options?: { is_disabled: boolean } }[] = [];

/** The assistant's service as far as the edge reaches it: what arrived, with the headers it came by. */
let assistant: ReturnType<typeof Bun.serve>;
const asked: { method: string; path: string; headers: Headers; body: string }[] = [];
let edgePublic: CryptoKey;

const b64 = (bytes: ArrayBuffer) => Buffer.from(bytes).toString("base64");

/** `wrangler dev` with these variables, on the one port the host knows the edge by; KV persists across restarts. */
async function startEdge(vars: Record<string, string>) {
  edge = Bun.spawn(
    ["bun", "x", "wrangler", "dev", "--port", String(EDGE_PORT), "--ip", "127.0.0.1", "--persist-to", join(dir, "kv"),
      ...Object.entries(vars).flatMap(([k, v]) => ["--var", `${k}:${v}`])],
    { cwd: resolve(import.meta.dir, ".."), stdout: "pipe", stderr: "pipe", env: { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" } },
  );
  (async () => {
    for await (const chunk of edge.stdout as ReadableStream<Uint8Array>) edgeLog += new TextDecoder().decode(chunk);
  })();
  await until(`${EDGE}/api/health`, "wrangler dev");
}

/** What the edge's totals hold of sign-ins, read from the database `wrangler dev` keeps. */
function signInsCounted(): Record<string, number> {
  const read = Bun.spawnSync(
    ["bun", "x", "wrangler", "d1", "execute", "COUNTS", "--local", "--persist-to", join(dir, "kv"), "--json", "--command",
      "SELECT step, SUM(times) AS times FROM page_counts WHERE surface = 'sign_in' GROUP BY step"],
    { cwd: resolve(import.meta.dir, ".."), env: { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" } },
  );
  if (read.exitCode !== 0) throw new Error(`the totals could not be read: ${read.stderr}`);
  const [{ results }] = JSON.parse(read.stdout.toString()) as [{ results: { step: string; times: number }[] }];
  return Object.fromEntries(results.map(({ step, times }) => [step, times]));
}

/** The same edge with its variables changed, as a `wrangler secret put` or `delete` would leave it. */
async function restartEdge(vars: Record<string, string>) {
  edge.kill();
  await edge.exited;
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    try {
      await fetch(`${EDGE}/api/health`);
      await Bun.sleep(250);
    } catch {
      return startEdge(vars);
    }
  }
  throw new Error("the old wrangler dev kept its port");
}

async function until(url: string, what: string) {
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    try {
      if ((await fetch(url)).status < 500) return;
    } catch {
      await Bun.sleep(250);
    }
  }
  throw new Error(`${what} did not start`);
}

beforeAll(async () => {
  if (!existsSync(BIN)) throw new Error(`no parcad at ${BIN}: build it with cargo build -p parcad-cli, or set PARCAD_BIN`);
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
  writeFileSync(join(dir, "edge.pub"), b64(await crypto.subtle.exportKey("raw", pair.publicKey)));
  edgePublic = pair.publicKey;
  const pkcs8 = b64(await crypto.subtle.exportKey("pkcs8", pair.privateKey));

  const minted = Bun.spawnSync([BIN, "token", "new", "acme", "--tokens", join(dir, "tokens")]);
  staticToken = minted.stdout.toString().trim();
  writerToken = Bun.spawnSync([BIN, "token", "new", "writer", "--tokens", join(dir, "tokens")]).stdout.toString().trim();
  host = Bun.spawn(
    [BIN, "serve", "--hosted", "--tokens", join(dir, "tokens"), "--tenants-dir", join(dir, "tenants"),
      "--public-host", EDGE, "--port", String(HOST_PORT), "--edge-key", join(dir, "edge.pub"), "--edge-origin", HOST,
      "--list-without-sign-in"],
    { stdout: "ignore", stderr: "pipe", env: { ...process.env, PARCAD_SEED_DIR: resolve(import.meta.dir, "../../examples") } },
  );
  await until(`${HOST}/api/health`, "parcad serve");

  const tables = Bun.spawnSync(
    ["bun", "x", "wrangler", "d1", "migrations", "apply", "COUNTS", "--local", "--persist-to", join(dir, "kv")],
    { cwd: resolve(import.meta.dir, ".."), env: { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" } },
  );
  if (tables.exitCode !== 0) throw new Error(`the totals' table was not made: ${tables.stderr}`);

  openai = await mockOpenAI(CHATGPT_ID, "edge-test-secret", () => `${EDGE}/callback/chatgpt`);
  telegram = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      if (!telegramUp) return Response.json({ ok: false, description: "down" }, { status: 503 });
      arrived.push({ path: new URL(request.url).pathname, ...((await request.json()) as object) } as (typeof arrived)[number]);
      return Response.json({ ok: true, result: {} });
    },
  });
  assistant = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const url = new URL(request.url);
      asked.push({ method: request.method, path: url.pathname + url.search, headers: request.headers, body: await request.text() });
      if (url.pathname.endsWith("/events")) {
        return new Response('data: {"type":"status","text":"Thinking"}\n\ndata: {"type":"stopped"}\n\n', { headers: { "content-type": "text/event-stream" } });
      }
      if (url.pathname === "/assistant") return Response.json({ state: "ready", parts_left: 13, resets_at: "2026-12-14T00:00:00.000Z" });
      return Response.json({ id: "hook-1a2b" });
    },
  });
  edgeVars = {
    PUBLIC_HOST: EDGE, ORIGIN: HOST, EDGE_KEY: pkcs8, TEST_SIGN_IN: "1", LIST_WITHOUT_SIGN_IN: "1",
    ASSISTANT: `http://127.0.0.1:${assistant.port}/`, TEST_COUNTRY: "UA-43",
    TELEGRAM_BOT_TOKEN: BOT_TOKEN, TELEGRAM_CHAT_ID: CHAT, TEST_TELEGRAM_API: `http://127.0.0.1:${telegram.port}`,
    CHATGPT_CLIENT_ID: CHATGPT_ID, CHATGPT_CLIENT_SECRET: "edge-test-secret", TEST_CHATGPT_ISSUER: openai.issuer,
  };
  await startEdge({ ...edgeVars, REVIEW_CODE: ACCESS_CODE, OPENAI_APPS_CHALLENGE: OPENAI_CHALLENGE });
}, 90_000);

afterAll(async () => {
  edge?.kill();
  host?.kill();
  openai?.stop();
  telegram?.stop(true);
  assistant?.stop(true);
  await Promise.all([edge?.exited, host?.exited]);
  rmSync(dir, { recursive: true, force: true });
});

/** A browser's cookies across one sign-in, and the languages it asks for. */
class Jar {
  constructor(readonly languages = "en") {}
  private cookies = new Map<string, string>();
  take(response: Response) {
    for (const line of response.headers.getSetCookie()) {
      const [pair] = line.split(";");
      const at = pair.indexOf("=");
      this.cookies.set(pair.slice(0, at), pair.slice(at + 1));
    }
  }
  header() {
    return [...this.cookies].map(([k, v]) => `${k}=${v}`).join("; ");
  }
}

async function go(jar: Jar, url: string, init: RequestInit = {}) {
  const response = await fetch(url, { ...init, redirect: "manual", headers: { "accept-language": jar.languages, ...(init.headers as object), cookie: jar.header() } });
  jar.take(response);
  return response;
}

const verifier = "a".repeat(43);
const challenge = async () =>
  Buffer.from(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))).toString("base64url");

async function register(): Promise<string> {
  const registered = await fetch(`${EDGE}/oauth/register`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      client_name: "Edge test client",
      redirect_uris: [REDIRECT],
      token_endpoint_auth_method: "none",
      grant_types: ["authorization_code", "refresh_token"],
      response_types: ["code"],
    }),
  });
  expect(registered.status).toBe(201);
  return ((await registered.json()) as { client_id: string }).client_id;
}

/** Open the sign-in page; its consent handle, and the jar that is bound to it. */
async function openSignIn(client: string, languages?: string) {
  const jar = new Jar(languages);
  const query = new URLSearchParams({
    response_type: "code", client_id: client, redirect_uri: REDIRECT, state: "client-state",
    code_challenge: await challenge(), code_challenge_method: "S256", scope: "mcp offline_access", resource: `${EDGE}/mcp`,
  });
  const page = await go(jar, `${EDGE}/authorize?${query}`);
  expect(page.status).toBe(200);
  const html = await page.text();
  expect(html).toContain("Edge test client");
  const handle = /name="handle" value="([^"]+)"/.exec(html)![1];
  const back = /name="back" value="([^"]+)"/.exec(html)![1].replaceAll("&amp;", "&");
  return { jar, handle, back, html };
}

const form = (fields: Record<string, string>) => ({
  method: "POST",
  headers: { "content-type": "application/x-www-form-urlencoded" },
  body: new URLSearchParams(fields).toString(),
});

async function tokenFor(client: string, location: string) {
  const back = new URL(location);
  expect(back.origin + back.pathname).toBe(REDIRECT);
  expect(back.searchParams.get("state")).toBe("client-state");
  const exchanged = await fetch(`${EDGE}/oauth/token`, form({
    grant_type: "authorization_code", code: back.searchParams.get("code")!, redirect_uri: REDIRECT,
    client_id: client, code_verifier: verifier, resource: `${EDGE}/mcp`,
  }));
  expect(exchanged.status).toBe(200);
  return (await exchanged.json()) as { access_token: string; refresh_token?: string; expires_in: number };
}

/** One JSON-RPC message to `/mcp`, with these headers. */
const mcp = (message: object, headers: Record<string, string> = {}) =>
  fetch(`${EDGE}/mcp`, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...headers },
    body: JSON.stringify(message),
  });

const initialize = (token?: string, headers: Record<string, string> = {}) =>
  mcp(
    { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "edge-test", version: "0" } } },
    { ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers },
  );

/** A session opened with no token, past its handshake: the headers that name it. */
async function visit(): Promise<Record<string, string>> {
  const opened = await initialize();
  expect(opened.status).toBe(200);
  const session = { "mcp-session-id": opened.headers.get("mcp-session-id")!, "mcp-protocol-version": "2025-06-18" };
  expect((await mcp({ jsonrpc: "2.0", method: "notifications/initialized" }, session)).status).toBe(202);
  return session;
}

const listProjects = { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "list_projects", arguments: {} } };

/** One tool call through the edge, after the handshake an MCP client makes; the reply as plain JSON or one SSE event. */
async function callTool(token: string, name: string, args: Record<string, unknown> = {}) {
  const opened = await initialize(token);
  expect(opened.status).toBe(200);
  const session = opened.headers.get("mcp-session-id");
  const headers = {
    "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${token}`,
    ...(session ? { "mcp-session-id": session } : {}),
  };
  const post = (message: object) => fetch(`${EDGE}/mcp`, { method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", ...message }) });
  await post({ method: "notifications/initialized" });
  const reply = await post({ id: 2, method: "tools/call", params: { name, arguments: args } });
  expect(reply.status).toBe(200);
  const body = await reply.text();
  const data = /^data: (.*)$/m.exec(body)?.[1] ?? body;
  return (JSON.parse(data) as { result: Result }).result;
}

interface Result {
  isError?: boolean;
  content: { text: string }[];
  structuredContent?: Record<string, unknown>;
  _meta?: Record<string, unknown>;
}

test("discovery names the edge as the authorization server, with registration and S256", async () => {
  const resource = await fetch(`${EDGE}/.well-known/oauth-protected-resource/mcp`);
  expect(resource.status).toBe(200);
  const metadata = (await resource.json()) as { resource: string; authorization_servers: string[] };
  expect(metadata.resource).toBe(`${EDGE}/mcp`);
  expect(metadata.authorization_servers).toEqual([EDGE]);
  const server = (await (await fetch(`${EDGE}/.well-known/oauth-authorization-server`)).json()) as Record<string, unknown>;
  // CIMD needs global_fetch_strictly_public, which only `--env production` sets
  // (wrangler.toml): a local edge must reach a host on 127.0.0.1.
  expect(server.client_id_metadata_document_supported).toBe(false);
  expect(server.registration_endpoint).toBe(`${EDGE}/oauth/register`);
  expect(server.code_challenge_methods_supported).toContain("S256");
  expect(server.scopes_supported).toContain("offline_access");
});

test("with no token the tools are listed, a call is challenged towards the metadata, and a stale token is told to sign in again", async () => {
  const session = await visit();
  const listed = await mcp({ jsonrpc: "2.0", id: 2, method: "tools/list" }, session);
  expect(listed.status).toBe(200);
  expect(await listed.text()).toContain('"name":"read_docs"');
  const refused = await mcp(listProjects, session);
  expect(refused.status).toBe(401);
  const challenge401 = refused.headers.get("www-authenticate") ?? "";
  expect(challenge401).toContain(`resource_metadata="${EDGE}/.well-known/oauth-protected-resource/mcp"`);
  expect(challenge401).not.toContain('realm="parcad"');
  expect((await fetch(`${EDGE}/mcp`, { headers: { accept: "text/event-stream", ...session } })).status).toBe(405);
  const browser = await initialize(undefined, { origin: "https://directory.example.test" });
  expect(browser.headers.get("access-control-allow-origin")).toBe("https://directory.example.test");
  expect(browser.headers.get("access-control-expose-headers")).toContain("WWW-Authenticate");
  const stale = await initialize("u-nobody:nogrant:notasecret");
  expect(stale.status).toBe(401);
  const challenge = stale.headers.get("www-authenticate") ?? "";
  expect(challenge).toContain('error="invalid_token"');
  expect(challenge).toContain('error_description="this server did not issue that token, or it has expired or been revoked: sign in again');
});

test("a listed address signs in, and its token reaches the host as a pass for a new account", async () => {
  const client = await register();
  const { jar, handle } = await openSignIn(client);
  const started = await go(jar, `${EDGE}/authorize`, form({ handle, method: "test", email: ALLOWED }));
  expect(started.status).toBe(302);
  const finished = await pastTheWelcome(jar, await go(jar, new URL(started.headers.get("location")!, EDGE).href), "chatgpt_apps");
  expect(finished.status).toBe(302);
  const token = await tokenFor(client, finished.headers.get("location")!);
  expect(token.expires_in).toBe(7 * 86_400);
  expect(token.refresh_token).toBeTruthy();

  const reply = await initialize(token.access_token);
  expect(reply.status).toBe(200);
  expect(await reply.text()).toContain('"serverInfo"');
  const accounts = readdirSync(join(dir, "tenants"));
  expect(accounts.some((name) => /^u-[a-z2-7]{10}$/.test(name))).toBe(true);

  // A client that connected before signing in keeps its session.
  const session = await visit();
  const called = await mcp(listProjects, { ...session, authorization: `Bearer ${token.access_token}` });
  expect(called.status).toBe(200);
  expect(await called.text()).toContain('"isError":false');
});

test("the host's own static token passes the edge untouched", async () => {
  const reply = await initialize(staticToken);
  expect(reply.status).toBe(200);
  expect(readdirSync(join(dir, "tenants"))).toContain("acme");
});

test("a download passes the edge under its own name, in whatever script that is", async () => {
  const exports = join(dir, "tenants/acme/.exports");
  mkdirSync(exports, { recursive: true });
  const exp = Math.floor(Date.now() / 1000) + 3600;
  /** A link as the host signs one (signing.rs), which is the only way the edge opens an export. */
  const link = (name: string) => {
    const path = `/api/exports/${encodeURIComponent(name)}`;
    const sig = createHmac("sha256", readFileSync(join(dir, "tokens.secret"))).update(`acme\n${path}\n${exp}`).digest("base64url");
    return `${EDGE}${path}?t=acme&exp=${exp}&sig=${sig}`;
  };
  for (const [name, named] of [
    ["bracket.3mf", 'attachment; filename="bracket.3mf"'],
    ["Кронштейн.3mf", "attachment; filename=\"part.3mf\"; filename*=UTF-8''%D0%9A%D1%80%D0%BE%D0%BD%D1%88%D1%82%D0%B5%D0%B9%D0%BD.3mf"],
    ["壁掛け M6.stl", "attachment; filename=\"M6.stl\"; filename*=UTF-8''%E5%A3%81%E6%8E%9B%E3%81%91%20M6.stl"],
    ['5" clamp 🚀.step', "attachment; filename=\"5 clamp.step\"; filename*=UTF-8''5%22%20clamp%20%F0%9F%9A%80.step"],
    ["полка-studio.png", "inline; filename=\"studio.png\"; filename*=UTF-8''%D0%BF%D0%BE%D0%BB%D0%BA%D0%B0-studio.png"],
  ]) {
    writeFileSync(join(exports, name), "model");
    const fetched = await fetch(link(name));
    expect([name, fetched.status, fetched.headers.get("content-disposition")]).toEqual([name, 200, named]);
  }
});

test("a message to the developer is listed, carried to them, and taken off the reply", async () => {
  const session = await visit();
  expect(await (await mcp({ jsonrpc: "2.0", id: 2, method: "tools/list" }, session)).text()).toContain('"name":"send_feedback"');

  const sent = await callTool(staticToken, "send_feedback", {
    message: "Крышка напечаталась с зазором, спасибо!", kind: "printed", contact: "maker@example.test",
  });
  expect(sent.isError).toBeFalsy();
  expect(sent.structuredContent?.delivered).toBe(true);
  expect(sent.structuredContent?.next).toContain("Delivered to parcad's developer. An answer goes to maker@example.test.");
  expect(JSON.parse(sent.content[0].text)).toEqual(sent.structuredContent);
  expect(sent._meta).toBeUndefined();
  expect(arrived).toHaveLength(1);
  expect(arrived[0]).toMatchObject({ path: `/bot${BOT_TOKEN}/sendMessage`, chat_id: CHAT, link_preview_options: { is_disabled: true } });
  expect(arrived[0].text).toStartWith("ParCAD · printed\n\nКрышка напечаталась с зазором, спасибо!\n\nAnswer to: maker@example.test");
  expect(arrived[0].text).not.toContain("account");

  const about = await callTool(staticToken, "send_feedback", {
    message: "This one will not shell.", kind: "problem", about_part: "bracket", opened_by: "yes, they can open my bracket",
  });
  expect(about.structuredContent?.next).toContain("No contact was given");
  expect(arrived[1].text).toContain('Part you may open: bracket, account acme ("yes, they can open my bracket")');
});

test("a message that did not arrive is reported undelivered, and the day's sixth is not sent at all", async () => {
  telegramUp = false;
  const lost = await callTool(staticToken, "send_feedback", { message: "Is anyone there?", kind: "question" });
  telegramUp = true;
  expect(lost.structuredContent?.delivered).toBe(false);
  expect(lost.structuredContent?.next).toContain(`Not delivered`);
  expect(lost.structuredContent?.next).toContain(`${EDGE}/terms`);
  expect(lost._meta).toBeUndefined();

  for (const message of ["four", "five"]) {
    expect((await callTool(staticToken, "send_feedback", { message, kind: "idea" })).structuredContent?.delivered).toBe(true);
  }
  const before = arrived.length;
  const sixth = await callTool(staticToken, "send_feedback", { message: "six", kind: "idea" });
  expect(sixth.structuredContent?.delivered).toBe(false);
  expect(sixth.structuredContent?.next).toContain("Not sent: this account has sent 5 messages today");
  expect(arrived).toHaveLength(before);
});

test("sign-up is open: an address nobody listed signs in to an account of its own", async () => {
  const client = await register();
  const { jar, handle } = await openSignIn(client);
  const started = await go(jar, `${EDGE}/authorize`, form({ handle, method: "test", email: "stranger@example.test" }));
  const finished = await pastTheWelcome(jar, await go(jar, new URL(started.headers.get("location")!, EDGE).href), "friend");
  expect(finished.status).toBe(302);
  expect((await tokenFor(client, finished.headers.get("location")!)).access_token).toBeTruthy();
});

test("a new account is offered a first request once, a returning one goes straight back, and the page is good once", async () => {
  const client = await register();
  const signIn = async () => {
    const { jar, handle } = await openSignIn(client);
    const started = await go(jar, `${EDGE}/authorize`, form({ handle, method: "test", email: "offered-once@example.test" }));
    return { jar, finished: await go(jar, new URL(started.headers.get("location")!, EDGE).href) };
  };
  const first = await signIn();
  expect(first.finished.status).toBe(200);
  expect(first.finished.headers.get("x-frame-options")).toBe("DENY");
  const page = await first.finished.text();
  expect(page).toContain('data-ask="With ParCAD, make ');
  const token = /name="t" value="([0-9a-f]+)"/.exec(page)![1];
  const back = await go(first.jar, `${EDGE}/welcome`, form({ t: token, a: "screw-top-jar" }));
  expect(back.status).toBe(302);
  expect((await tokenFor(client, back.headers.get("location")!)).access_token).toBeTruthy();
  const again = await go(first.jar, `${EDGE}/welcome`, form({ t: token, a: "screw-top-jar" }));
  expect(again.status).toBe(400);
  expect(await again.text()).toContain("Your sign-in went through");

  const second = await signIn();
  expect(second.finished.status).toBe(302);
});

/** A new account's sign-in stops at the page with first requests: this goes on without one and gives back where it leads. */
async function pastTheWelcome(jar: Jar, finished: Response): Promise<Response> {
  if (finished.status !== 200) return finished;
  const page = await finished.text();
  expect(page).toContain("You're in");
  const token = /name="t" value="([0-9a-f]+)"/.exec(page)?.[1];
  expect(token).toBeTruthy();
  return go(jar, `${EDGE}/welcome`, form({ t: token!, a: "" }));
}

/** The test way in, start to finish: this address's tokens through `client`. */
async function signInAs(client: string, email: string) {
  const { jar, handle } = await openSignIn(client);
  const started = await go(jar, `${EDGE}/authorize`, form({ handle, method: "test", email }));
  const finished = await pastTheWelcome(jar, await go(jar, new URL(started.headers.get("location")!, EDGE).href));
  expect(finished.status).toBe(302);
  return tokenFor(client, finished.headers.get("location")!);
}

test("a signed-in page reads and writes its account's parts under /mcp/api, from another origin", async () => {
  const page = "https://page.example.test";
  const { access_token } = await signInAs(await register(), "window@example.test");
  const asPage = { authorization: `Bearer ${access_token}`, origin: page };

  const preflight = await fetch(`${EDGE}/mcp/api/projects`, {
    method: "OPTIONS",
    headers: { origin: page, "access-control-request-method": "GET", "access-control-request-headers": "authorization" },
  });
  expect(preflight.status).toBeLessThan(300);
  expect(preflight.headers.get("access-control-allow-origin")).toBe(page);

  const listed = await fetch(`${EDGE}/mcp/api/projects`, { headers: asPage });
  expect(listed.status).toBe(200);
  expect(listed.headers.get("access-control-allow-origin")).toBe(page);
  expect(((await listed.json()) as { projects: string[] }).projects).toContain("bracket");

  const made = await fetch(`${EDGE}/mcp/api/projects/${encodeURIComponent("from the window")}`, {
    method: "POST",
    headers: { ...asPage, "content-type": "application/json" },
    body: JSON.stringify({ op: "create", script: "return box(10, 10, 10);" }),
  });
  expect(made.status).toBe(200);
  const seen = await callTool(access_token, "list_projects");
  expect(JSON.parse(seen.content[0].text).projects).toContain("from the window");

  // Without a token the page is told to sign in, and can read that it was.
  const refused = await fetch(`${EDGE}/mcp/api/projects`, { headers: { origin: page } });
  expect(refused.status).toBe(401);
  expect(refused.headers.get("access-control-allow-origin")).toBe(page);
  // The host's own path stays shut to a token of the edge's: it is bound to /mcp.
  expect((await fetch(`${EDGE}/api/projects`, { headers: asPage })).status).toBe(404);
});

test("a signed-in page reaches the assistant's service under /mcp/api/assistant, as its account, with its own bearer and the country", async () => {
  const page = "https://page.example.test";
  const { access_token } = await signInAs(await register(), "assistant@example.test");
  const account = ((await (await fetch(`${EDGE}/mcp/account`, { headers: { authorization: `Bearer ${access_token}` } })).json()) as { account: string }).account;
  // What a page claims about itself is dropped: only the edge says where a request is from and whose bearer it carries.
  const asPage = { authorization: `Bearer ${access_token}`, origin: page, "x-parcad-country": "US", "x-parcad-region": "CA", "x-parcad-bearer": "someone-elses" };
  asked.length = 0;

  const state = await fetch(`${EDGE}/mcp/api/assistant`, { headers: asPage });
  expect(state.status).toBe(200);
  expect(state.headers.get("access-control-allow-origin")).toBe(page);
  expect(await state.json()).toMatchObject({ state: "ready", parts_left: 13 });

  const made = await fetch(`${EDGE}/mcp/api/assistant/jobs`, {
    method: "POST",
    headers: { ...asPage, "content-type": "application/json" },
    body: JSON.stringify({ prompt: "A wall hook", open: "bracket" }),
  });
  expect(await made.json()).toEqual({ id: "hook-1a2b" });
  const events = await fetch(`${EDGE}/mcp/api/assistant/jobs/hook-1a2b/events?after=3`, { headers: asPage });
  expect(events.headers.get("content-type")).toContain("text/event-stream");
  expect(await events.text()).toContain('{"type":"stopped"}');
  expect((await fetch(`${EDGE}/mcp/api/assistant/jobs/hook-1a2b`, { method: "DELETE", headers: asPage })).status).toBe(200);

  expect(asked.map((request) => `${request.method} ${request.path}`)).toEqual([
    "GET /assistant",
    "POST /jobs",
    "GET /jobs/hook-1a2b/events?after=3",
    "DELETE /jobs/hook-1a2b",
  ]);
  expect(JSON.parse(asked[1].body)).toEqual({ prompt: "A wall hook", open: "bracket" });
  const service = `http://127.0.0.1:${assistant.port}`;
  for (const { headers } of asked) {
    expect(headers.get("x-parcad-bearer")).toBe(access_token);
    expect(headers.get("x-parcad-country")).toBe("UA");
    expect(headers.get("x-parcad-region")).toBe("43");
    expect(headers.get("cookie")).toBeNull();
    // The pass is the edge's, for this service and no other, and names the account the token signs in.
    const [header, claims, signature] = headers.get("authorization")!.replace(/^Bearer /, "").split(".");
    const signed = await crypto.subtle.verify({ name: "Ed25519" }, edgePublic, Buffer.from(signature, "base64url"), new TextEncoder().encode(`${header}.${claims}`));
    expect(signed).toBe(true);
    expect(JSON.parse(Buffer.from(claims, "base64url").toString())).toMatchObject({ iss: EDGE, aud: service, sub: account });
  }

  // With no token there is no assistant to reach, and nothing is sent on.
  asked.length = 0;
  expect((await fetch(`${EDGE}/mcp/api/assistant`, { headers: { origin: page } })).status).toBe(401);
  expect(asked).toEqual([]);
  // The window's other routes still go to the host.
  expect((await fetch(`${EDGE}/mcp/api/projects`, { headers: asPage })).status).toBe(200);
  expect(asked).toEqual([]);
});

test("INVITE_ONLY lets in listed addresses only, from the variable or the namespace", async () => {
  const kv = new Map([["allow:listed@example.test", "1"]]);
  const env = (vars: Partial<Env>) =>
    ({ ...vars, ACCOUNTS: { get: async (key: string) => kv.get(key) ?? null } }) as unknown as Env;
  expect(await allowed(env({}), "anyone@example.test")).toBe(true);
  const invite = env({ INVITE_ONLY: "1", ALLOW_EMAILS: "Named@Example.test, other@example.test" });
  expect(await allowed(invite, "named@example.test")).toBe(true);
  expect(await allowed(invite, "listed@example.test")).toBe(true);
  expect(await allowed(invite, "anyone@example.test")).toBe(false);
});

test("a sign-in by email takes the code it sent, after a wrong one", async () => {
  const client = await register();
  const { jar, handle, back } = await openSignIn(client);
  const asked = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "email", email: ALLOWED }));
  expect(asked.status).toBe(200);
  const state = /name="state" value="([^"]+)"/.exec(await asked.text())![1];
  const deadline = Date.now() + 10_000;
  let code: string | undefined;
  while (!code && Date.now() < deadline) {
    code = new RegExp(`sign-in code for ${ALLOWED}: (\\d{6})`).exec(edgeLog)?.[1];
    if (!code) await Bun.sleep(100);
  }
  expect(code).toBeTruthy();
  const wrong = code === "000000" ? "111111" : "000000";
  const missed = await go(jar, `${EDGE}/callback/email?${new URLSearchParams({ state, code: wrong })}`);
  expect(missed.status).toBe(400);
  const again = await missed.text();
  expect(again).toContain("That code is not right");
  expect(again).toContain(ALLOWED);
  expect(again).toContain("Use another address");
  const right = await go(jar, `${EDGE}/callback/email?${new URLSearchParams({ state, code: code! })}`);
  expect(right.status).toBe(302);
  expect((await tokenFor(client, right.headers.get("location")!)).access_token).toBeTruthy();

  const twice = await go(jar, `${EDGE}/callback/email?${new URLSearchParams({ state, code: code! })}`);
  expect(twice.status).toBe(200);
  expect(await twice.text()).toContain("You're signed in");
  const guessed = await go(jar, `${EDGE}/callback/email?${new URLSearchParams({ state, code: wrong })}`);
  expect(guessed.status).toBe(400);
  expect(await guessed.text()).toContain("That code has run out");
});

test("a sign-in is in the browser's language from its first page to the new account's first request", async () => {
  const { words: say, first } = LANGUAGES.find(({ tag }) => tag === "ja")!;
  const client = await register();
  const { jar, handle, back, html } = await openSignIn(client, "ja,en-US;q=0.9");
  expect(html).toContain(`<h1>${say.signIn}</h1>`);
  const refused = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "email", email: "no address" }));
  expect(await refused.text()).toContain(say.notAddress);
  const asked = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "email", email: "ja@example.test" }));
  expect(await asked.text()).toContain(say.checkEmail);
  const again = await openSignIn(client, "ja,en-US;q=0.9");
  const started = await go(again.jar, `${EDGE}/authorize`, form({ handle: again.handle, method: "test", email: "ja@example.test" }));
  const offer = await go(again.jar, new URL(started.headers.get("location")!, EDGE).href);
  const page = await offer.text();
  expect(page).toContain(`<h1>${say.makeFirst}</h1>`);
  expect(page).toContain(first.request.replace("{0}", first.requests["knurled-knob"]));
});

test("the code page leads back to a sign-in page for the same client, and nowhere else", async () => {
  const client = await register();
  const { jar, handle, back } = await openSignIn(client);
  const asked = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "email", email: "back@example.test" }));
  const link = /<a href="(\/authorize\?[^"]+)">Use another address</.exec(await asked.text())![1].replaceAll("&amp;", "&");
  expect(link).toBe(back);
  const reopened = await go(jar, `${EDGE}${link}`);
  expect(reopened.status).toBe(200);
  expect(await reopened.text()).toContain("Edge test client");

  const elsewhere = await openSignIn(client);
  const forged = await go(elsewhere.jar, `${EDGE}/authorize`, form({ handle: elsewhere.handle, back: "https://evil.test/", method: "email", email: "forged@example.test" }));
  expect(await forged.text()).not.toContain("evil.test");
});

test("the host's health and front page pass through", async () => {
  const health = (await (await fetch(`${EDGE}/api/health`)).json()) as {
    hosted: boolean;
    photo: boolean;
    viewer: boolean;
    build?: string;
  };
  expect(health.hosted).toBe(true);
  expect(typeof health.photo).toBe("boolean");
  expect(typeof health.viewer).toBe("boolean");
  if (health.build !== undefined) {
    expect(health.build.trim().length).toBeGreaterThan(0);
  }
  expect((await fetch(`${EDGE}/`)).status).toBe(200);
  expect((await fetch(`${EDGE}/somewhere-else`)).status).toBe(404);
});

test("OpenAI's domain challenge is the token alone, as plain text", async () => {
  const challenge = await fetch(`${EDGE}/.well-known/openai-apps-challenge`);
  expect(challenge.status).toBe(200);
  expect(challenge.headers.get("content-type")).toBe("text/plain; charset=utf-8");
  expect(await challenge.text()).toBe(OPENAI_CHALLENGE);
  expect((await fetch(`${EDGE}/.well-known/openai-apps-challenge`, { method: "HEAD" })).status).toBe(200);
});

test("the edge says where to report a vulnerability, in the file its build has just dated", async () => {
  const served = await fetch(`${EDGE}${SECURITY_TXT}`);
  expect(served.status).toBe(200);
  expect(served.headers.get("content-type")).toBe("text/plain; charset=utf-8");
  expect(problem(await served.text())).toBeNull();
});

/** A sign-in through ChatGPT, with OpenAI's part played by the mock: the claims its ID token carries, and the key it is signed with. */
/** A sign-in sent off to ChatGPT, and what it was sent with. */
async function chatgptStarted() {
  const client = await register();
  const { jar, handle, back, html } = await openSignIn(client);
  expect(html).toContain('value="chatgpt"');
  const started = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "chatgpt" }));
  expect(started.status).toBe(302);
  const to = new URL(started.headers.get("location")!);
  expect(to.origin + to.pathname).toBe(`${openai.issuer}/api/accounts/authorize`);
  const asked = Object.fromEntries(to.searchParams);
  expect(asked).toMatchObject({
    client_id: CHATGPT_ID, response_type: "code", scope: "openid email", code_challenge_method: "S256",
    redirect_uri: `${EDGE}/callback/chatgpt`,
  });
  expect(asked.nonce).toBeTruthy();
  return { client, jar, asked, state: asked.state };
}

async function chatgptSignIn(claims: Record<string, unknown>, key?: CryptoKey) {
  const { client, jar, asked } = await chatgptStarted();
  const code = crypto.randomUUID();
  openai.codes.set(code, { challenge: asked.code_challenge, claims: { nonce: asked.nonce, ...claims }, key });
  return { client, finished: await pastTheWelcome(jar, await go(jar, `${EDGE}/callback/chatgpt?${new URLSearchParams({ code, state: asked.state })}`)) };
}

test("a sign-in through ChatGPT reads the address from OpenAI's signed ID token and opens an account", async () => {
  const { client, finished } = await chatgptSignIn({ email: "gpt@example.test", email_verified: true });
  expect(finished.status).toBe(302);
  const token = await tokenFor(client, finished.headers.get("location")!);
  expect((await initialize(token.access_token)).status).toBe(200);
});

test("a sign-in through ChatGPT is refused when OpenAI's token does not prove the address", async () => {
  const address = { email: "gpt@example.test", email_verified: true };
  const past = Math.floor(Date.now() / 1000) - 7200;
  const cases: [Record<string, unknown>, CryptoKey | undefined, string][] = [
    [{ email: "gpt@example.test", email_verified: false }, undefined, "ChatGPT has not verified this account's address"],
    [{ ...address, nonce: "from-another-sign-in" }, undefined, "belongs to another attempt"],
    [{ ...address, aud: "oaiapp_someone_else" }, undefined, "was issued for another app"],
    [{ ...address, iat: past, exp: past + 3600 }, undefined, "has run out"],
    [address, openai.stranger, "does not carry OpenAI's signature"],
  ];
  const before = signInsCounted();
  for (const [claims, key, reason] of cases) {
    const { finished } = await chatgptSignIn(claims, key);
    expect(finished.status).toBe(400);
    expect(await finished.text()).toContain(escape(reason));
  }
  // An alert is read from these: a sign-in that ended, and one the provider broke, not one whose account has no address.
  expect(before.done_chatgpt).toBe(1);
  expect(before.failed_chatgpt).toBeUndefined();
  const junk = await fetch(`${EDGE}/authorize`, { method: "POST", body: "no form", headers: { "content-type": "text/plain" } });
  expect(junk.status).toBe(400);
  for (const [error, title] of [["access_denied", "Sign-in was cancelled"], ["server_error", "Sign-in did not go through"]]) {
    const { jar, state } = await chatgptStarted();
    const back = await go(jar, `${EDGE}/callback/chatgpt?${new URLSearchParams({ error, state })}`);
    expect(await back.text()).toContain(title);
  }
  const after = signInsCounted();
  // The four that OpenAI's token spoiled and the one OpenAI said it could not manage; giving up is no failure.
  expect(after).toEqual({ ...before, failed_chatgpt: cases.length - 1 + 1 });
  expect(Object.keys(after).filter((step) => !/^(done|failed)_(google|github|chatgpt|email|test|server)$/.test(step))).toEqual([]);
});

test("a way in whose secrets are missing is not offered", () => {
  const env = { GOOGLE_CLIENT_ID: "id", GITHUB_CLIENT_SECRET: "secret", CHATGPT_CLIENT_ID: "oaiapp_x" } as unknown as Env;
  expect(configured(env, "google")).toBe(false);
  expect(configured(env, "github")).toBe(false);
  expect(configured(env, "chatgpt")).toBe(false);
  expect(configured({ ...env, CHATGPT_CLIENT_SECRET: "s" } as Env, "chatgpt")).toBe(true);
});

/** A sign-in by access code: the quiet link on the sign-in page, then its form. */
async function accessSignIn(code: string, as?: string) {
  const client = as ?? (await register());
  const { jar, handle, back, html } = await openSignIn(client);
  expect(html).toContain("Have an access code?");
  const asked = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "access-code" }));
  expect(asked.status).toBe(200);
  expect(asked.headers.get("x-frame-options")).toBe("DENY");
  expect(await asked.text()).toContain('name="code"');
  const sent = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "access-code", code }));
  return { client, sent };
}

let reviewToken = "";
let rotatedToken = "";

const accountOf = (token: string): string => token.slice(0, token.indexOf(":"));

test("the access code signs in as an account of its own, which sees the shipped parts", async () => {
  const { client, sent } = await accessSignIn(`  ${ACCESS_CODE}\n`);
  expect(sent.status).toBe(302);
  reviewToken = (await tokenFor(client, sent.headers.get("location")!)).access_token;
  expect(accountOf(reviewToken)).toMatch(new RegExp(`^${REVIEWER_PREFIX}[0-9a-f]{10}$`));
  const listed = await callTool(reviewToken, "list_projects");
  expect(listed.isError).toBeFalsy();
  expect(JSON.parse(listed.content[0].text).projects).toContain("bracket");
  expect(readdirSync(join(dir, "tenants"))).toContain(accountOf(reviewToken));
});

test("a second reviewer through the same client gets another account and leaves the first one signed in", async () => {
  const shared = await register();
  const first = await accessSignIn(ACCESS_CODE, shared);
  const firstToken = (await tokenFor(shared, first.sent.headers.get("location")!)).access_token;
  const second = await accessSignIn(ACCESS_CODE, shared);
  const secondToken = (await tokenFor(shared, second.sent.headers.get("location")!)).access_token;
  expect(accountOf(secondToken)).not.toBe(accountOf(firstToken));
  expect((await callTool(secondToken, "list_projects")).isError).toBeFalsy();
  expect((await initialize(firstToken)).status).toBe(200);
  expect((await callTool(firstToken, "list_projects")).isError).toBeFalsy();
});

test("a wrong access code says so and nothing else, and ten in an hour shut out the right one too", async () => {
  const client = await register();
  const { jar, handle, back } = await openSignIn(client);
  for (let i = 0; i < WRONG_PER_HOUR; i++) {
    const wrong = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "access-code", code: `${ACCESS_CODE.slice(0, -1)}${i}` }));
    expect(wrong.status).toBe(400);
    const page = await wrong.text();
    expect(page).toContain("That code is not right.");
    expect(page).not.toContain(REVIEWER_PREFIX);
  }
  const locked = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "access-code", code: ACCESS_CODE }));
  expect(locked.status).toBe(429);
  expect(await locked.text()).toContain("Too many wrong codes in the last hour");
});

test("a new code shuts out the old code's tokens, and its own door is open", async () => {
  await restartEdge({ ...edgeVars, REVIEW_CODE: ROTATED_CODE });
  const old = await initialize(reviewToken);
  expect(old.status).toBe(401);
  expect(old.headers.get("www-authenticate")).toContain('error="invalid_token", error_description="this server did not issue that token');
  const stale = await accessSignIn(ACCESS_CODE);
  expect(stale.sent.status).toBe(400);
  expect(await stale.sent.text()).toContain("That code is not right.");
  const { client, sent } = await accessSignIn(ROTATED_CODE);
  expect(sent.status).toBe(302);
  rotatedToken = (await tokenFor(client, sent.headers.get("location")!)).access_token;
  expect((await callTool(rotatedToken, "list_projects")).isError).toBeFalsy();
}, 60_000);

test("with no code set there is no link and no route, and the last code's tokens stop working", async () => {
  await restartEdge(edgeVars);
  expect((await fetch(`${EDGE}/.well-known/openai-apps-challenge`)).status).toBe(404);
  const { jar, handle, back, html } = await openSignIn(await register());
  expect(html).not.toContain("access code");
  expect(html).not.toContain("access-code");
  const tried = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "access-code", code: ROTATED_CODE }));
  const unknown = await go(jar, `${EDGE}/authorize`, form({ handle, back, method: "no-such-way", code: ROTATED_CODE }));
  expect(tried.status).toBe(400);
  expect(tried.status).toBe(unknown.status);
  expect((await tried.text()).replace("access-code", "")).toBe((await unknown.text()).replace("no-such-way", ""));
  expect(rotatedToken).toBeTruthy();
  expect((await initialize(rotatedToken)).status).toBe(401);
}, 60_000);

test("with no chat set, a message is reported undelivered", async () => {
  const { TELEGRAM_BOT_TOKEN: _token, TELEGRAM_CHAT_ID: _chat, ...vars } = edgeVars;
  await restartEdge(vars);
  const before = arrived.length;
  const nowhere = await callTool(writerToken, "send_feedback", { message: "Nowhere to go.", kind: "idea" });
  expect(nowhere.structuredContent?.delivered).toBe(false);
  expect(nowhere.structuredContent?.next).toContain(`${EDGE}/terms`);
  expect(nowhere._meta).toBeUndefined();
  expect(arrived).toHaveLength(before);
}, 120_000);

test("a client that keeps its token in each browser signs in twice without ending the first and is told its user's address; any other client's second sign-in ends its first, and it is told none", async () => {
  const page = await register();
  const app = await register();
  await restartEdge({ ...edgeVars, BROWSER_CLIENTS: `https://elsewhere.example.test/client.json, ${page}` });

  const laptop = await signInAs(page, "two-browsers@example.test");
  const phone = await signInAs(page, "two-browsers@example.test");
  const who = (token: string) => fetch(`${EDGE}/mcp/account`, { headers: { authorization: `Bearer ${token}` } }).then((r) => r.json()) as Promise<{ account: string; email: string | null }>;
  expect(await who(phone.access_token)).toMatchObject({ account: expect.stringMatching(/^u-/), email: "two-browsers@example.test" });
  expect((await fetch(`${EDGE}/mcp/api/projects`, { headers: { authorization: `Bearer ${phone.access_token}` } })).status).toBe(200);
  expect((await fetch(`${EDGE}/mcp/api/projects`, { headers: { authorization: `Bearer ${laptop.access_token}` } })).status).toBe(200);

  const before = await signInAs(app, "one-app@example.test");
  const after = await signInAs(app, "one-app@example.test");
  expect((await initialize(after.access_token)).status).toBe(200);
  expect((await initialize(before.access_token)).status).toBe(401);
  // An app is told which account its token opens, and never the address.
  expect(await who(after.access_token)).toMatchObject({ account: expect.stringMatching(/^u-/), email: null });
}, 60_000);

test("while the host is gone its spare answers the same tokens, and before that it is asked nothing", async () => {
  const port = freePort();
  const spare = Bun.spawn(
    [BIN, "serve", "--hosted", "--tokens", join(dir, "tokens"), "--tenants-dir", join(dir, "spare"),
      "--public-host", EDGE, "--port", String(port), "--edge-key", join(dir, "edge.pub"), "--edge-origin", HOST],
    { stdout: "ignore", stderr: "ignore", env: { ...process.env, PARCAD_SEED_DIR: resolve(import.meta.dir, "../../examples") } },
  );
  try {
    await until(`http://127.0.0.1:${port}/api/health`, "the spare");
    await restartEdge({ ...edgeVars, TEST_SPARE: `http://127.0.0.1:${port}` });
    const { access_token } = await signInAs(await register(), "outage@example.test");
    const projects = () => fetch(`${EDGE}/mcp/api/projects`, { headers: { authorization: `Bearer ${access_token}` } });
    const calm = await projects();
    expect([calm.status, calm.headers.get("x-parcad-spare")]).toEqual([200, null]);
    expect((await fetch(`${EDGE}/far/awake`)).status).toBe(404);

    host.kill();
    await host.exited;
    const stood = await projects();
    expect([stood.status, stood.headers.get("x-parcad-spare")]).toEqual([200, "1"]);
    expect((await callTool(access_token, "list_projects")).isError).toBeFalsy();
    expect((await callTool(staticToken, "list_projects")).isError).toBeFalsy();
  } finally {
    spare.kill();
    await spare.exited;
  }
}, 90_000);
