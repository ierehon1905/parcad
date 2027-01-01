/**
 * Where a new account from Claude goes once it has signed in: from Claude's site to a first request and a new
 * chat that opens when Claude has connected, from its apps to the request to take back, and from the middle of
 * a chat straight back to it. The whole Worker, asked as a browser and as Claude's own server ask it.
 */

import { Database } from "bun:sqlite";
import { afterAll, afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";
import { readFileSync } from "node:fs";

import type { Env } from "../src/env";
import "./workers";

const { default: edge } = await import("../src/index");

const EDGE = "http://127.0.0.1:1";
const CLAUDE = "https://claude.ai/oauth/mcp-oauth-client-metadata";
const BACK = "https://claude.ai/api/mcp/auth_callback";
/** One of the addresses Anthropic publishes for its connectors. */
const CLAUDES_SERVER = "160.79.104.10";
const VERIFIER = "a".repeat(43);

/** The host, which refuses a guest the one call this test makes as one. */
const host = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null, { status: 401 }) });

/** The runtime's flag of production's `global_fetch_strictly_public`, without which a client's document is not read. */
Object.assign(globalThis, { Cloudflare: { compatibilityFlags: { global_fetch_strictly_public: true } } });

const realFetch = globalThis.fetch;
/** Claude says who it is in a document on its own site. */
const document = { client_id: CLAUDE, client_name: "Claude", redirect_uris: [BACK], grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" };
globalThis.fetch = Object.assign(
  async (input: RequestInfo | URL, init?: RequestInit) => (new Request(input, init).url === CLAUDE ? Response.json(document) : realFetch(input, init)),
  realFetch,
);

afterAll(() => {
  globalThis.fetch = realFetch;
  Reflect.deleteProperty(globalThis, "Cloudflare");
  host.stop(true);
});

function namespace(): KVNamespace {
  const kept = new Map<string, { value: string; metadata: unknown }>();
  const read = (key: string, how?: unknown) => {
    const value = kept.get(key)?.value ?? null;
    return value !== null && (how === "json" || (how as { type?: string } | undefined)?.type === "json") ? JSON.parse(value) : value;
  };
  return {
    get: async (key: string, how?: unknown) => read(key, how),
    getWithMetadata: async (key: string, how?: unknown) => ({ value: read(key, how), metadata: kept.get(key)?.metadata ?? null }),
    put: async (key: string, value: string, how?: { metadata?: unknown }) => void kept.set(key, { value, metadata: how?.metadata }),
    delete: async (key: string) => void kept.delete(key),
    list: async ({ prefix = "" } = {}) => ({ keys: [...kept].filter(([name]) => name.startsWith(prefix)).map(([name, { metadata }]) => ({ name, metadata })), list_complete: true }),
  } as unknown as KVNamespace;
}

/** D1 is SQLite: the same statements, run on the migrations' own tables. */
function database() {
  const db = new Database(":memory:");
  for (const name of ["0001_page_counts", "0002_connected"]) db.run(readFileSync(new URL(`../migrations/${name}.sql`, import.meta.url), "utf8"));
  const prepare = (sql: string) => ({ bind: (...values: (string | number)[]) => ({ run: async () => db.query(sql).run(...values), first: async () => db.query(sql).get(...values) }) });
  return { db, prepare, batch: (all: { run(): Promise<unknown> }[]) => Promise.all(all.map((one) => one.run())) };
}

const { privateKey } = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
const EDGE_KEY = Buffer.from(await crypto.subtle.exportKey("pkcs8", privateKey)).toString("base64");

let env: Env;
let counts: ReturnType<typeof database>;
beforeEach(() => {
  counts = database();
  env = { PUBLIC_HOST: EDGE, ORIGIN: host.url.origin, EDGE_KEY, TEST_SIGN_IN: "1", GUESTS: "1", OAUTH_KV: namespace(), ACCOUNTS: namespace(), COUNTS: counts } as unknown as Env;
});

afterEach(() => void setSystemTime());

const ctx = { waitUntil() {}, passThroughOnException() {}, props: {} } as unknown as ExecutionContext;
const ask = (path: string, init?: RequestInit) => edge.fetch!(new Request(new URL(path, EDGE), init) as Parameters<NonNullable<typeof edge.fetch>>[0], env, ctx) as Promise<Response>;
const form = (fields: Record<string, string>): RequestInit => ({ method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(fields).toString() });

/** A person's browser: what it is given after signing in as a new address, and the browser to go on with. */
async function signIn({ scope = "mcp offline_access", site = "cross-site" } = {}) {
  const cookies = new Map<string, string>();
  const go = async (path: string, init: RequestInit = {}, from = "same-origin") => {
    const headers = { ...(init.headers as object), "sec-fetch-site": from, cookie: [...cookies].map((pair) => pair.join("=")).join("; ") };
    const response = await ask(path, { ...init, headers });
    for (const line of response.headers.getSetCookie()) {
      const [name, value] = line.split(";")[0].split(/=(.*)/s);
      cookies.set(name, value);
    }
    return response;
  };
  const code_challenge = Buffer.from(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(VERIFIER))).toString("base64url");
  const query = new URLSearchParams({ response_type: "code", client_id: CLAUDE, redirect_uri: BACK, state: "s", code_challenge, code_challenge_method: "S256", scope, resource: `${EDGE}/mcp` });
  const page = await (await go(`/authorize?${query}`, {}, site)).text();
  const said = (name: string) => new RegExp(`name="${name}" value="([^"]+)"`).exec(page)![1].replaceAll("&amp;", "&");
  const started = await go("/authorize", form({ handle: said("handle"), back: said("back"), method: "test", email: "new@example.test" }));
  return { go, back: said("back"), finished: await go(started.headers.get("location")!) };
}

/** Claude's server, taking its tokens for the code it was sent. */
async function connects(code: string) {
  const answer = await ask("/oauth/token", form({ grant_type: "authorization_code", code, redirect_uri: BACK, client_id: CLAUDE, code_verifier: VERIFIER, resource: `${EDGE}/mcp` }));
  expect(answer.status).toBe(200);
  return (await answer.json()) as { access_token: string; refresh_token: string };
}

const codeIn = (response: Response) => {
  expect(response.status).toBe(302);
  const to = new URL(response.headers.get("location")!);
  expect(to.origin + to.pathname).toBe(BACK);
  return to.searchParams.get("code")!;
};

test("from Claude's site: a request is picked, and its chat waits until Claude has connected", async () => {
  const { go, finished } = await signIn();
  const page = await finished.text();
  expect(page).toContain("it is copied and a new Claude chat opens");
  const token = /name="t" value="([0-9a-f]{32})"/.exec(page)![1];
  expect(page).toContain(`/chat?t=${token}`);

  const waiting = await go(`/chat?t=${token}&copied`);
  expect(waiting.headers.get("x-frame-options")).toBe("DENY");
  const shown = await waiting.text();
  expect(shown).toContain("Request copied");
  expect(shown).toContain(`location.replace("https://claude.ai/new")`);
  expect((await go(`/chat/ready?t=${token}`)).status).toBe(202);

  const code = codeIn(await go("/welcome", form({ t: token, a: "screw-top-jar" })));
  expect((await go(`/chat/ready?t=${token}`)).status).toBe(202);
  const { refresh_token } = await connects(code);
  expect((await go(`/chat/ready?t=${token}`)).status).toBe(204);
  expect((await go("/chat/ready?t=another")).status).toBe(202);

  // The page's id stays out of the sign-in, so a renewal writes no mark.
  counts.db.run("DELETE FROM connected");
  expect((await ask("/oauth/token", form({ grant_type: "refresh_token", refresh_token, client_id: CLAUDE }))).status).toBe(200);
  expect(counts.db.query("SELECT * FROM connected").all()).toEqual([]);
});

test("an own idea opens the chat with nothing copied, and the page says nothing of a request", async () => {
  const page = await (await ask("/chat?t=ab12")).text();
  expect(page).toContain("Opening Claude…");
  expect(page).not.toMatch(/Request copied|Paste it/);
});

test("from Claude's apps, which open the sign-in from no site: the request is taken back, and no chat opens here", async () => {
  for (const site of ["none", ""]) {
    counts = database();
    env = { ...env, OAUTH_KV: namespace(), ACCOUNTS: namespace(), COUNTS: counts as unknown as D1Database };
    const page = await (await signIn({ site })).finished.text();
    expect(page).toContain("Back to Claude<");
    expect(page).not.toContain("window.open");
  }
});

test("a sign-in started over in the same browser still knows the site it came from", async () => {
  const { back } = await signIn();
  const again = await (await ask(back, { headers: { "sec-fetch-site": "same-origin" } })).text();
  expect(/name="back" value="([^"]+)"/.exec(again)![1].replaceAll("&amp;", "&")).toBe(back);
});

test("from the middle of a chat: a guest's refusal names the scope that leads straight back to it", async () => {
  const call = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "export_part", arguments: {} } });
  const refused = (from: string) => ask("/mcp", { method: "POST", headers: { "content-type": "application/json", "cf-connecting-ip": from }, body: call });
  const challenge = (await refused(CLAUDES_SERVER)).headers.get("www-authenticate")!;
  expect(challenge).toContain(`resource_metadata="${EDGE}/.well-known/oauth-protected-resource/mcp"`);
  const scope = /scope="([^"]+)"/.exec(challenge)![1];
  expect(scope).toBe("mcp mid-chat");
  expect((await refused("203.0.113.7")).headers.get("www-authenticate")).toContain('scope="mcp"');

  const { finished } = await signIn({ scope: `${scope} offline_access` });
  await connects(codeIn(finished));
  expect(counts.db.query("SELECT * FROM connected").all()).toEqual([]);
});

test("totals that cannot be reached keep nobody waiting, and no sign-in from finishing", async () => {
  const gone = () => Promise.reject(new Error("D1 is away"));
  env = { ...env, COUNTS: { prepare: () => ({ bind: () => ({ run: gone, first: gone }) }), batch: gone } as unknown as D1Database };
  const { go, finished } = await signIn();
  const token = /name="t" value="([0-9a-f]{32})"/.exec(await finished.text())![1];
  expect((await go(`/chat/ready?t=${token}`)).status).toBe(204);
  await connects(codeIn(await go("/welcome", form({ t: token, a: "" }))));
});

/** ChatGPT lost My parts on the thirtieth day of a sign-in it had used all month. */
test("a sign-in lasts for as long as its app is used, and ends after 30 days without it", async () => {
  const DAY = 86_400_000;
  const signedInAt = Date.now();
  const onDay = (day: number) => setSystemTime(new Date(signedInAt + day * DAY));
  const renew = (refresh_token: string) => ask("/oauth/token", form({ grant_type: "refresh_token", refresh_token, client_id: CLAUDE }));

  const { finished } = await signIn({ scope: "mcp mid-chat offline_access" });
  let token = (await connects(codeIn(finished))).refresh_token;
  const lastUse = 91;
  for (let day = 7; day <= lastUse; day += 7) {
    onDay(day);
    const renewed = await renew(token);
    expect([day, renewed.status]).toEqual([day, 200]);
    const given = (await renewed.json()) as { refresh_token: string; expires_in: number };
    expect([day, given.expires_in]).toEqual([day, 7 * 86_400]);
    token = given.refresh_token;
  }

  onDay(lastUse + 31);
  const late = await renew(token);
  expect(late.status).toBe(400);
  expect(await late.json()).toMatchObject({ error: "invalid_grant" });
});
