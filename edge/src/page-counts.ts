/**
 * Daily totals of what people do on parcad.dev, from its own pages.
 *
 * A row is a day, a page and a name from `counted.ts`, with how many. Nothing
 * else a request carries is kept: no address, no browser, no account, and no
 * two counts can be told to be one person's. A browser that asks not to be
 * tracked is answered and not counted, and so is a crawler.
 *
 * In a database of its own rather than beside the sign-in's `count:` keys: KV
 * loses one of two counts made at once, and strangers' writes would spend the
 * allowance sign-ins are kept with. `bun tools/page-counts.ts` reads them.
 */

import { COUNTED, type Surface } from "./counted";
import type { Env } from "./env";

/** How long a day's totals are kept, which the privacy notice says. */
const KEPT_DAYS = 730;

/** Room for every name there is, and for nothing much longer. */
const MOST_BYTES = 2048;

const dayOf = (time: number) => new Date(time).toISOString().slice(0, 10);

const done = () => new Response(null, { status: 204, headers: { "cache-control": "no-store" } });

/** The names of a report that are in the list, each once; null for what no page of ours sends. */
export function readReport(text: string): { surface: Surface; steps: string[] } | null {
  let said: unknown;
  try {
    said = JSON.parse(text);
  } catch {
    return null;
  }
  const { on, steps } = (said ?? {}) as { on?: unknown; steps?: unknown };
  if (typeof on !== "string" || !Object.hasOwn(COUNTED, on) || !Array.isArray(steps)) return null;
  const surface = on as Surface;
  const known: readonly string[] = COUNTED[surface];
  return { surface, steps: known.filter((step) => steps.includes(step)) };
}

/** Whether the browser asks sites not to follow it, by either header there is for it. */
const asksNotTo = (request: Request) => request.headers.get("sec-gpc") === "1" || request.headers.get("dnt") === "1";

/** A page's scripts run for search engines and link previews too, which outnumber people on a quiet day. */
const isCrawler = (request: Request) => /bot|crawl|spider|headless|lighthouse|preview|inspection/i.test(request.headers.get("user-agent") ?? "bot");

/** Adds one to `step` of `surface` for the UTC day of `now`, once it is run; undefined where nothing is counted. */
export const adding = (env: Env, surface: string, step: string, now: number): D1PreparedStatement | undefined =>
  env.COUNTS?.prepare("INSERT INTO page_counts (day, surface, step, times) VALUES (?1, ?2, ?3, 1) ON CONFLICT DO UPDATE SET times = times + 1").bind(dayOf(now), surface, step);

/** Adds a page's report to the day's totals. */
export async function countPage(request: Request, env: Env, now = Date.now()): Promise<Response> {
  if (request.method !== "POST") return new Response("a page's counts are posted here", { status: 405, headers: { allow: "POST" } });
  // Another site's page cannot add to these from its visitors' browsers.
  if ((request.headers.get("sec-fetch-site") ?? "same-origin") !== "same-origin") return new Response("only parcad.dev's own pages count here", { status: 403 });
  if (Number(request.headers.get("content-length") ?? "0") > MOST_BYTES) return new Response("a report is a short list of names", { status: 413 });
  const text = await request.text();
  if (text.length > MOST_BYTES) return new Response("a report is a short list of names", { status: 413 });
  const report = readReport(text);
  if (!report) return new Response('a report is {"on":"site","steps":["opened"]}, with names from edge/src/counted.ts', { status: 400 });
  if (!env.COUNTS || report.steps.length === 0 || asksNotTo(request) || isCrawler(request)) return done();
  const forget = env.COUNTS.prepare("DELETE FROM page_counts WHERE day < ?1").bind(dayOf(now - KEPT_DAYS * 86_400_000));
  await env.COUNTS.batch([forget, ...report.steps.map((step) => adding(env, report.surface, step, now)!)]);
  return done();
}
