/**
 * Parts shared by link, under `/p/`: pages the host draws for anyone, and
 * "Report this part", which goes to the developer's chat as a message of
 * `send_feedback` does. Nobody signs in here, and of a visitor's request the
 * host gets the address and what a cache already holds.
 * docs/HOSTING.md, "Shared parts".
 */

import type { Env } from "./env";
import { toDeveloper } from "./feedback";
import { reach } from "./reach";

const SHARED = "/p/";
/** `/p/<slug>/report`; a slug goes into a command the developer pastes, so nothing else is let through. */
const REPORT = /^\/p\/([a-z0-9-]{12,60})\/report$/;

/** Reports taken in an hour, everyone's together: a flood would bury the real one and every other message. */
export const REPORTS_PER_HOUR = 30;
/** A report at its longest is under 10 KB, percent-encoded. */
const REPORT_BYTES = 32 * 1024;

/** What the page's form sends for each choice (`REASONS` in crates/parcad-host/src/shared_page.rs), as the developer reads it. */
export const REASONS: Record<string, string> = {
  copied: "It copies someone's work",
  illegal: "It is dangerous or illegal",
  personal: "It shows someone's personal details",
  other: "Something else",
};

export const isShared = (path: string): boolean => path.startsWith(SHARED);

const host = (env: Env, path: string, init: RequestInit = {}) => reach(new Request(new URL(path, env.ORIGIN), { redirect: "manual", ...init }), env);

export async function sharedPart(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const reported = REPORT.exec(url.pathname)?.[1];
  if (request.method === "POST" && reported) return report(request, env, url, reported);
  if (request.method !== "GET" && request.method !== "HEAD") return new Response(null, { status: 405, headers: { allow: "GET, HEAD" } });
  const headers = new Headers();
  const held = request.headers.get("if-none-match");
  if (held) headers.set("if-none-match", held);
  return host(env, url.pathname + url.search, { method: request.method, headers });
}

async function report(request: Request, env: Env, url: URL, slug: string): Promise<Response> {
  // Browsers say where a form came from; one on another site was not filled in on this page.
  const from = request.headers.get("sec-fetch-site");
  if (from !== null && from !== "same-origin") return new Response("A report is sent from the part's own page.", { status: 403 });
  const said = await written(request);
  if (!said) return new Response("Choose what is wrong and say what we should know: go back to the form.", { status: 400 });

  // The page a report ends on is the part's, so a part nobody can open any more answers as its page does.
  const thanks = await host(env, `/p/${slug}/reported`);
  if (thanks.status !== 200) return thanks;
  await thanks.body?.cancel();

  const page = `${url.origin}/p/${slug}`;
  const lines = [
    "ParCAD · a shared part was reported",
    "",
    page,
    "",
    REASONS[said.reason],
    said.details,
    ...(said.contact ? ["", `Answer to: ${said.contact}`] : []),
    "",
    "To take it down, with a reason its owner will read:",
    `docker exec parcad parcad shared take-down /data/tenants ${slug} --why "…"`,
  ];
  const sent = (await room(env)) && (await toDeveloper(env, lines.join("\n")));
  if (!sent) return new Response((await host(env, `/p/${slug}/not-reported`)).body, { status: 503, headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
  return new Response(null, { status: 303, headers: { location: `/p/${slug}/reported`, "cache-control": "no-store" } });
}

/** What the form says, or null for one its page would not have let through. */
async function written(request: Request): Promise<{ reason: string; details: string; contact: string } | null> {
  if (!(Number(request.headers.get("content-length")) <= REPORT_BYTES)) return null;
  const form = await request.formData().catch(() => null);
  const field = (name: string, most: number) => {
    const value = form?.get(name);
    return typeof value === "string" ? value.trim().slice(0, most) : "";
  };
  const reason = field("reason", 20);
  const details = field("details", 2000);
  if (!Object.hasOwn(REASONS, reason) || !details) return null;
  return { reason, details, contact: field("contact", 200).replace(/\s+/g, " ") };
}

/** Whether this hour has room for one more report, which it then takes. */
async function room(env: Env): Promise<boolean> {
  const key = `reports:${Math.floor(Date.now() / 3_600_000)}`;
  const taken = Number((await env.ACCOUNTS.get(key)) ?? "0");
  if (taken >= REPORTS_PER_HOUR) return false;
  await env.ACCOUNTS.put(key, String(taken + 1), { expirationTtl: 7200 });
  return true;
}
