/**
 * A first part before sign-in, whole: the edge under `wrangler dev` with GUESTS in front of a real
 * `parcad serve --hosted --guests`. A person in Claude makes a part with no account, is asked to sign in
 * for its file, and finds it in the account; everybody else meets what they meet without the switch.
 *
 * Needs the same parcad as edge.test.ts.
 */

import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Subprocess } from "bun";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

function freePort(): number {
  const held = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response() });
  const { port } = held;
  held.stop(true);
  return port!;
}

const EDGE_PORT = freePort();
const HOST = `http://127.0.0.1:${freePort()}`;
const EDGE = `http://127.0.0.1:${EDGE_PORT}`;
const REDIRECT = "http://127.0.0.1:9/callback";
const BIN = process.env.PARCAD_BIN ?? resolve(import.meta.dir, "../../target/debug/parcad");
/** One of the addresses Anthropic publishes for its connectors, and one of nobody's. */
const CLAUDE = "160.79.104.10";
const ELSEWHERE = "203.0.113.7";
const SCRIPT = "return box(40, 20, 6);";

const dir = mkdtempSync(join(tmpdir(), "parcad-guests-"));
let host: Subprocess;
let edge: Subprocess;

const b64 = (bytes: ArrayBuffer) => Buffer.from(bytes).toString("base64");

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
  writeFileSync(join(dir, "tokens"), "");
  const pkcs8 = b64(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  host = Bun.spawn(
    [BIN, "serve", "--hosted", "--tokens", join(dir, "tokens"), "--tenants-dir", join(dir, "tenants"), "--guests", join(dir, "guests"),
      "--public-host", EDGE, "--port", new URL(HOST).port, "--edge-key", join(dir, "edge.pub"), "--edge-origin", HOST],
    { stdout: "ignore", stderr: "ignore", env: { ...process.env, PARCAD_SEED_DIR: resolve(import.meta.dir, "../../examples") } },
  );
  const cwd = resolve(import.meta.dir, "..");
  const env = { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" };
  const tables = Bun.spawnSync(["bun", "x", "wrangler", "d1", "migrations", "apply", "COUNTS", "--local", "--persist-to", join(dir, "kv")], { cwd, env });
  if (tables.exitCode !== 0) throw new Error(`the totals' table was not made: ${tables.stderr}`);
  const vars = { PUBLIC_HOST: EDGE, ORIGIN: HOST, EDGE_KEY: pkcs8, TEST_SIGN_IN: "1", GUESTS: "1" };
  edge = Bun.spawn(
    ["bun", "x", "wrangler", "dev", "--port", String(EDGE_PORT), "--ip", "127.0.0.1", "--inspector-port", String(freePort()), "--persist-to", join(dir, "kv"),
      ...Object.entries(vars).flatMap(([name, value]) => ["--var", `${name}:${value}`])],
    { cwd, stdout: "ignore", stderr: "ignore", env },
  );
  await Promise.all([until(`${HOST}/api/health`, "parcad serve"), until(`${EDGE}/api/health`, "wrangler dev")]);
}, 90_000);

afterAll(async () => {
  edge?.kill();
  host?.kill();
  await Promise.all([edge?.exited, host?.exited]);
  rmSync(dir, { recursive: true, force: true });
});

/** One message as Claude's servers send it: no session, each by itself. */
function send(method: string, params: Record<string, unknown> = {}, { from = CLAUDE, token }: { from?: string; token?: string } = {}) {
  return fetch(`${EDGE}/mcp`, {
    method: "POST",
    headers: {
      "content-type": "application/json", accept: "application/json, text/event-stream", "cf-connecting-ip": from,
      "mcp-protocol-version": "2026-07-28", "mcp-method": method, ...(params.name ? { "mcp-name": String(params.name) } : {}),
      ...(token ? { authorization: `Bearer ${token}` } : {}),
    },
    body: JSON.stringify({
      jsonrpc: "2.0", id: 1, method,
      params: { ...params, _meta: { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { name: "claude-code", version: "1" }, "io.modelcontextprotocol/clientCapabilities": {} } },
    }),
  });
}

/** A tool's answer, once it has one. */
async function call(name: string, args: Record<string, unknown>, who?: { from?: string; token?: string }) {
  const reply = await send("tools/call", { name, arguments: args }, who);
  expect(reply.status).toBe(200);
  const body = await reply.text();
  const { result } = JSON.parse(/^data: (\{.*)$/m.exec(body)?.[1] ?? body) as { result: { isError?: boolean; content: { text: string }[] } };
  expect(result.isError ?? false).toBe(false);
  return JSON.parse(result.content[0].text) as { name: string; not_signed_in?: string; projects?: string[]; script?: string };
}

/** Sign in as this address, and the account's token. */
async function signIn(email: string): Promise<string> {
  const cookies = new Map<string, string>();
  const go = async (url: string, init: RequestInit = {}) => {
    const response = await fetch(url, { ...init, redirect: "manual", headers: { ...(init.headers as object), cookie: [...cookies].map(([name, value]) => `${name}=${value}`).join("; ") } });
    for (const line of response.headers.getSetCookie()) {
      const [name, value] = line.split(";")[0].split(/=(.*)/s);
      cookies.set(name, value);
    }
    return response;
  };
  const form = (fields: Record<string, string>) => ({ method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(fields).toString() });
  const registered = await fetch(`${EDGE}/oauth/register`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ client_name: "Guests test client", redirect_uris: [REDIRECT], token_endpoint_auth_method: "none", grant_types: ["authorization_code"], response_types: ["code"] }),
  });
  const { client_id } = (await registered.json()) as { client_id: string };
  const verifier = "a".repeat(43);
  const code_challenge = Buffer.from(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))).toString("base64url");
  const query = { response_type: "code", client_id, redirect_uri: REDIRECT, state: "s", code_challenge, code_challenge_method: "S256", scope: "mcp offline_access", resource: `${EDGE}/mcp` };
  const page = await (await go(`${EDGE}/authorize?${new URLSearchParams(query)}`)).text();
  const handle = /name="handle" value="([^"]+)"/.exec(page)![1];
  const callback = await go(`${EDGE}/authorize`, form({ handle, method: "test", email }));
  const welcome = await (await go(new URL(callback.headers.get("location")!, EDGE).href)).text();
  const back = await go(`${EDGE}/welcome`, form({ t: /name="t" value="([^"]+)"/.exec(welcome)![1], a: "" }));
  const code = new URL(back.headers.get("location")!).searchParams.get("code")!;
  const token = await fetch(`${EDGE}/oauth/token`, form({ grant_type: "authorization_code", code, redirect_uri: REDIRECT, client_id, code_verifier: verifier, resource: `${EDGE}/mcp` }));
  return ((await token.json()) as { access_token: string }).access_token;
}

/** That an answer is the sign-in a client can start. */
function asksToSignIn(reply: Response) {
  expect(reply.status).toBe(401);
  expect(reply.headers.get("www-authenticate")).toContain(`resource_metadata="${EDGE}/.well-known/oauth-protected-resource/mcp"`);
}

test("everybody but Claude is asked to sign in at the first request, as without the switch", async () => {
  asksToSignIn(await send("server/discover", {}, { from: ELSEWHERE }));
  asksToSignIn(await send("tools/list", {}, { from: ELSEWHERE }));
  asksToSignIn(await send("tools/call", { name: "save_project", arguments: { name: "hook", script: SCRIPT } }, { from: ELSEWHERE }));
  asksToSignIn(await send("tools/list", {}, { token: "u-nobody:nogrant:notasecret" }));
});

test("the host itself lets nobody in without the edge's word", async () => {
  const save = { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "save_project", arguments: { name: "hook", script: SCRIPT } } };
  for (const said of [{}, { "cf-connecting-ip": CLAUDE }]) {
    for (const body of [save, { jsonrpc: "2.0", id: 1, method: "tools/list" }]) {
      const reply = await fetch(`${HOST}/mcp`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...said }, body: JSON.stringify(body) });
      expect(reply.status).toBe(401);
    }
  }
});

test("a person in Claude makes a part with no account, signs in for its file, and has it in the account", async () => {
  expect((await send("tools/list")).status).toBe(200);
  const saved = await call("save_project", { name: "hook", script: SCRIPT });
  expect(saved.name).toMatch(/^hook-[a-z2-9]{10}$/);
  expect(saved.not_signed_in).toContain("kept for one day");
  expect((await call("read_project", { name: saved.name })).script).toBe(SCRIPT);

  asksToSignIn(await send("tools/call", { name: "export_part", arguments: { project: saved.name, format: "3mf" } }));
  asksToSignIn(await send("tools/call", { name: "my_parts", arguments: {} }));

  const token = await signIn("guest@example.test");
  expect((await call("read_project", { name: saved.name }, { token })).script).toBe(SCRIPT);
  const listed = await call("list_projects", {}, { token });
  expect(listed.projects).toContain("hook");
  expect(listed.projects).not.toContain(saved.name);
  expect(listed.not_signed_in).toBeUndefined();
  expect(readdirSync(join(dir, "guests")).filter((guest) => existsSync(join(dir, "guests", guest, `${saved.name}.parcad`)))).toEqual([]);

  const stranger = await signIn("stranger@example.test");
  const asked = await send("tools/call", { name: "read_project", arguments: { name: saved.name } }, { token: stranger });
  expect(await asked.text()).toContain('"isError":true');
});
