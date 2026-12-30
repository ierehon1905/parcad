/**
 * What the edge sends on to the host: the request as it came, at the origin,
 * with the bearer replaced by a pass or kept when it is the host's own token.
 */

import { type Env, loopbackHost } from "./env";
import { sign } from "./pass";
import { reach } from "./reach";

/** Hop-by-hop and edge-only headers, and the visitor's address in every form: none of it reaches the host. */
const DROPPED = ["host", "cookie", "x-forwarded-host", "cf-connecting-ip", "cf-connecting-ipv6", "true-client-ip", "x-forwarded-for", "x-real-ip", "cf-ipcountry"];

function toOrigin(request: Request, env: Env, authorization: string | null, path?: string): Request {
  const url = new URL(request.url);
  const target = new URL((path ?? url.pathname) + url.search, env.ORIGIN);
  const headers = new Headers(request.headers);
  for (const name of DROPPED) headers.delete(name);
  if (authorization === null) headers.delete("authorization");
  else headers.set("authorization", authorization);
  return new Request(target, {
    method: request.method,
    headers,
    body: request.body,
    redirect: "manual",
  });
}

/** A request whose account the edge has signed in: forwarded with a pass, to `path` on the host when that is not the path it came by. */
export async function asAccount(request: Request, env: Env, account: string, path?: string): Promise<Response> {
  const pass = await sign(env.EDGE_KEY, env.PUBLIC_HOST, env.ORIGIN, account);
  return reach(toOrigin(request, env, `Bearer ${pass}`, path), env);
}

/**
 * Where a signed-in browser reaches the routes behind the window: a token is
 * bound to `/mcp` and what is under it (RFC 8707), so the host's `/api/<route>`
 * is `/mcp/api/<route>` here. ParCAD web signed in calls these.
 */
const WINDOW = "/mcp/api/";

/** The host's path for a window request, or null for a path that is not one. */
export function windowRoute(path: string): string | null {
  return path.startsWith(WINDOW) ? path.slice("/mcp".length) : null;
}

/**
 * Where a signed-in page reaches the built-in assistant: a window route by its
 * path, answered by the assistant's service and not by the host.
 */
const ASSISTANT = "/mcp/api/assistant";

/** The assistant service's path for a request to it, or null for a path that is not one. */
export function assistantRoute(path: string): string | null {
  if (path === ASSISTANT) return "/assistant";
  return path.startsWith(`${ASSISTANT}/`) ? path.slice(ASSISTANT.length) : null;
}

/**
 * Whether this server has a built-in assistant, for anyone who asks: a page
 * nobody is signed in to yet reads it to know whether to offer one.
 */
export function assistantOffer(env: Env): Response {
  return Response.json(
    { assistant: Boolean(env.ASSISTANT) },
    { headers: { "access-control-allow-origin": "*", "cache-control": "public, max-age=300" } },
  );
}

/** What the edge alone may tell the assistant: a request that brings its own is not believed. */
const SAID_BY_THE_EDGE = ["x-parcad-bearer", "x-parcad-country", "x-parcad-region"];

/**
 * Where a request came from, as Cloudflare places its address: the country,
 * and the part of it where a listed country has parts that are not. The
 * assistant chooses its model provider by it and keeps it nowhere; nothing
 * else of the visitor's address goes on.
 */
function placed(request: Request, env: Env): { country?: string; region?: string } {
  if (env.TEST_COUNTRY && loopbackHost(env)) {
    const [country, region] = env.TEST_COUNTRY.split("-");
    return { country, region };
  }
  const cf = (request as Request<unknown, IncomingRequestCfProperties>).cf;
  return { country: cf?.country, region: cf?.regionCode };
}

/**
 * A signed-in request for the assistant, sent on to its service with a pass
 * naming the account, the person's own bearer (a job builds through `/mcp` as
 * them, so the part lands in their account under their limits), and the
 * country the request came from.
 */
export async function toAssistant(request: Request, env: Env, account: string, route: string): Promise<Response> {
  if (!env.ASSISTANT) return Response.json({ error: "this server has no built-in assistant" }, { status: 404 });
  const service = env.ASSISTANT.replace(/\/+$/, "");
  const headers = new Headers(request.headers);
  for (const name of [...DROPPED, ...SAID_BY_THE_EDGE]) headers.delete(name);
  const bearer = /^bearer\s+(\S+)$/i.exec(request.headers.get("authorization") ?? "")?.[1];
  if (bearer) headers.set("x-parcad-bearer", bearer);
  headers.set("authorization", `Bearer ${await sign(env.EDGE_KEY, env.PUBLIC_HOST, service, account)}`);
  const from = placed(request, env);
  if (from.country) headers.set("x-parcad-country", from.country);
  if (from.region) headers.set("x-parcad-region", from.region);
  try {
    return await fetch(new Request(service + route + new URL(request.url).search, { method: request.method, headers, body: request.body, redirect: "manual" }));
  } catch {
    return Response.json({ error: "the assistant is not answering: try again in a minute" }, { status: 502 });
  }
}

/** A request the host checks itself: a static token, or a signed link with none. */
export function untouched(request: Request, env: Env): Promise<Response> {
  return reach(toOrigin(request, env, request.headers.get("authorization")), env);
}

/** Who a pass names for somebody who may make a first part before they sign in: no account has this name. */
const GUEST = "-visitor";

/**
 * A request to `/mcp` with no bearer: the host answers a listing for anyone
 * and anything else with 401. A `guest`'s goes with a pass that says so, since
 * the host answers whoever finds its own address. The reply wears the CORS
 * headers the library puts on every reply it forwards, so a browser client
 * reads both alike.
 */
export async function asVisitor(request: Request, env: Env, guest: boolean): Promise<Response> {
  const pass = guest ? `Bearer ${await sign(env.EDGE_KEY, env.PUBLIC_HOST, env.ORIGIN, GUEST)}` : null;
  const response = await reach(toOrigin(request, env, pass), env);
  const origin = request.headers.get("origin");
  if (!origin) return response;
  const cors = new Response(response.body, response);
  cors.headers.set("access-control-allow-origin", origin);
  cors.headers.set("access-control-allow-methods", "*");
  cors.headers.set("access-control-allow-headers", "Authorization, *");
  cors.headers.set("access-control-max-age", "86400");
  cors.headers.append("vary", "Origin");
  cors.headers.set("access-control-expose-headers", "WWW-Authenticate, Retry-After");
  return cors;
}

/**
 * Whether a bearer is the host's own static token rather than one this edge
 * issued: the library's tokens are `userId:grantId:secret`, a static token is
 * base64url with no colon.
 */
export function isStaticToken(request: Request): boolean {
  const header = request.headers.get("authorization") ?? "";
  const match = /^bearer\s+(\S+)$/i.exec(header.trim());
  return match !== null && /^[A-Za-z0-9_-]{20,}$/.test(match[1]);
}
