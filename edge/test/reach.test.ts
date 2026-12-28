/** Which of two servers answers a request: the host, or the spare once the host is gone. */

import { afterEach, expect, test } from "bun:test";

import type { Env } from "../src/env";
import { reach } from "../src/reach";

type Handler = (request: Request) => Response | Promise<Response>;
const running: ReturnType<typeof Bun.serve>[] = [];

function server(fetch: Handler, port = 0) {
  const one = Bun.serve({ port, hostname: "127.0.0.1", idleTimeout: 60, fetch });
  running.push(one);
  return one;
}

afterEach(() => {
  for (const one of running.splice(0)) one.stop(true);
});

const says = (text: string, status = 200) => new Response(text, { status, headers: { "x-parcad-answered": "1" } });
const at = (one: { port?: number }) => `http://127.0.0.1:${one.port}`;

/** The host as `handler` has it, healthy unless it says otherwise, and a spare that repeats what it is asked. */
function pair(handler: Handler, healthy = () => true) {
  const seen: string[] = [];
  const host = server((request) => (new URL(request.url).pathname === "/api/health" ? (healthy() ? Response.json({ version: "0.0.94" }) : new Response("gone", { status: 530 })) : handler(request)));
  const spare = server(async (request) => {
    seen.push(`${request.method} ${new URL(request.url).pathname}${new URL(request.url).search} ${request.headers.get("authorization")} ${await request.text()}`);
    return says("the spare");
  });
  const env = { PUBLIC_HOST: "http://127.0.0.1:1", ORIGIN: at(host), TEST_SPARE: at(spare) } as Env;
  const ask = (body: string | null = "{}") =>
    reach(new Request(`${at(host)}/mcp?x=1`, { method: body === null ? "GET" : "POST", body, headers: { authorization: "Bearer a", ...(body === null ? {} : { "content-length": String(body.length) }) } }), env);
  return { host, seen, env, ask };
}

test("the host answers while it is there, its own refusals too", async () => {
  let status = 200;
  const { ask, seen } = pair(() => says("the host", status));
  for (status of [200, 401, 429, 500, 503]) {
    const answer = await ask();
    expect([answer.status, await answer.text(), answer.headers.get("x-parcad-spare")]).toEqual([status, "the host", null]);
  }
  expect(seen).toEqual([]);
});

test("a host that is gone is stood in for, with the request as it was", async () => {
  let there = false;
  const { ask, seen } = pair(() => (there ? says("the host") : new Response("error code: 1033", { status: 530 })), () => there);
  const answer = await ask('{"save":1}');
  expect([answer.status, await answer.text(), answer.headers.get("x-parcad-spare")]).toEqual([200, "the spare", "1"]);
  expect(seen).toEqual(['POST /mcp?x=1 Bearer a {"save":1}']);

  // For a while nobody waits to find the same again, though the host is back.
  there = true;
  expect(await (await ask(null)).text()).toBe("the spare");
});

test("a host nothing listens for is stood in for", async () => {
  const { host, ask } = pair(() => says("the host"));
  host.stop(true);
  expect(await (await ask()).text()).toBe("the spare");
});

test("a reply lost on the way from a host that is there is not asked of the spare", async () => {
  const { ask, seen } = pair(() => new Response("bad gateway", { status: 502 }));
  expect((await ask()).status).toBe(502);
  expect(seen).toEqual([]);
});

test("a long build is waited for, and a host that went silent is not", async () => {
  let healthy = true;
  const slow = pair(async () => (await Bun.sleep(6_000), says("built")), () => healthy);
  const silent = pair(() => new Promise<Response>(() => {}), () => false);
  const began = Date.now();
  const [built, stood] = await Promise.all([slow.ask(), silent.ask().then(async (answer) => [await answer.text(), Date.now() - began] as const)]);
  expect(await built.text()).toBe("built");
  expect(stood[0]).toBe("the spare");
  expect(stood[1]).toBeLessThan(9_000);
}, 20_000);

test("without a spare nothing changes", async () => {
  const { ask, env } = pair(() => new Response("error code: 1033", { status: 530 }), () => false);
  delete env.TEST_SPARE;
  expect((await ask()).status).toBe(530);
});

test("a spare that cannot be reached either says when to try again", async () => {
  const { host, ask, env } = pair(() => says("the host"));
  host.stop(true);
  env.TEST_SPARE = "http://127.0.0.1:1";
  const answer = await ask();
  expect([answer.status, answer.headers.get("retry-after")]).toEqual([503, "60"]);
});
