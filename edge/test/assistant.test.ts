/**
 * The edge's way to the assistant's service, without a Worker: which paths are
 * its own, what a server with no assistant says, and where the country comes from.
 */

import { afterAll, expect, test } from "bun:test";

import type { Env } from "../src/env";
import { assistantOffer, assistantRoute, toAssistant, windowRoute } from "../src/forward";

const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"])) as CryptoKeyPair;
const EDGE_KEY = Buffer.from(await crypto.subtle.exportKey("pkcs8", pair.privateKey)).toString("base64");
const seen: Headers[] = [];
const service = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: (request) => (seen.push(request.headers), Response.json({ state: "ready" })) });
afterAll(() => service.stop(true));

const env = (vars: Partial<Env>) => ({ PUBLIC_HOST: "https://mcp.example.test", ORIGIN: "https://origin.example.test", EDGE_KEY, ...vars }) as Env;
/** A request as Cloudflare hands one to a Worker: `cf` says where its address is. */
const from = (cf: Record<string, string> | undefined, headers: Record<string, string> = {}) =>
  Object.assign(new Request("https://mcp.example.test/mcp/api/assistant", { headers: { authorization: "Bearer the-page-token", ...headers } }), { cf });

test("the assistant's paths are its own, and the window's others stay the host's", () => {
  expect(assistantRoute("/mcp/api/assistant")).toBe("/assistant");
  expect(assistantRoute("/mcp/api/assistant/jobs")).toBe("/jobs");
  expect(assistantRoute("/mcp/api/assistant/jobs/hook-1a2b/events")).toBe("/jobs/hook-1a2b/events");
  expect(assistantRoute("/mcp/api/assistants")).toBeNull();
  expect(assistantRoute("/mcp/api/projects")).toBeNull();
  expect(assistantRoute("/mcp")).toBeNull();
  expect(windowRoute("/mcp/api/projects")).toBe("/api/projects");
});

test("a server with no assistant says so, which is why its window draws none", async () => {
  const reply = await toAssistant(from({ country: "ES" }), env({}), "u-one", "/assistant");
  expect(reply.status).toBe(404);
  expect(await reply.json()).toEqual({ error: "this server has no built-in assistant" });
});

test("anyone may ask whether the server has an assistant, from any page", async () => {
  const withOne = assistantOffer(env({ ASSISTANT: "https://assistant.example.test" }));
  expect(await withOne.json()).toEqual({ assistant: true });
  expect(withOne.headers.get("access-control-allow-origin")).toBe("*");
  expect(await assistantOffer(env({})).json()).toEqual({ assistant: false });
});

test("the country is Cloudflare's, with the region, and a test's only on this machine", async () => {
  const assistant = `http://127.0.0.1:${service.port}`;
  seen.length = 0;
  await toAssistant(from({ country: "UA", regionCode: "30" }, { "x-parcad-country": "US", "cf-ipcountry": "US", "x-forwarded-for": "203.0.113.7" }), env({ ASSISTANT: assistant }), "u-one", "/assistant");
  await toAssistant(from(undefined), env({ ASSISTANT: assistant }), "u-one", "/assistant");
  // TEST_COUNTRY on a public host is not read: nothing but Cloudflare places a request there.
  await toAssistant(from({ country: "RU" }), env({ ASSISTANT: assistant, TEST_COUNTRY: "ES" }), "u-one", "/assistant");
  await toAssistant(from({ country: "RU" }), env({ ASSISTANT: assistant, TEST_COUNTRY: "ES", PUBLIC_HOST: "http://127.0.0.1:8788" }), "u-one", "/assistant");
  const said = seen.map((headers) => [headers.get("x-parcad-country"), headers.get("x-parcad-region")]);
  expect(said).toEqual([["UA", "30"], [null, null], ["RU", null], ["ES", null]]);
  expect(seen[0].get("x-parcad-bearer")).toBe("the-page-token");
  expect(seen[0].get("cf-ipcountry")).toBeNull();
  expect(seen[0].get("x-forwarded-for")).toBeNull();
});

test("a service that is down is said to be, in words the window shows", async () => {
  const reply = await toAssistant(from({ country: "ES" }), env({ ASSISTANT: "http://127.0.0.1:9" }), "u-one", "/assistant");
  expect(reply.status).toBe(502);
  expect(await reply.json()).toEqual({ error: "the assistant is not answering: try again in a minute" });
});
