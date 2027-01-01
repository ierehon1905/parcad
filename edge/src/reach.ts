/**
 * The host, or the spare that stands in for it while it cannot be reached
 * (docs/HOSTING.md, "A spare"). Both keep every account in the same storage,
 * so whichever answers has what the other one saved.
 *
 * A request the host never answered is asked again of the spare, a save too:
 * nobody was told it is saved, and one that did get into storage before the
 * host went is found there, so the second try changes nothing or says so.
 */

import { type Env, loopbackHost } from "./env";

/** On everything the host itself says (`ANSWERED` in crates/parcad-host/src/http.rs): an error without it is from what stands between. */
const ANSWERED = "x-parcad-answered";
/** On what the spare answers, for whoever watches the server. */
const BY_THE_SPARE = "x-parcad-spare";
/** How long a reply is waited for before the host is asked whether it is there at all. A long build is, every time. */
const ASK_AFTER_MS = 5_000;
const ALIVE_WITHIN_MS = 3_000;
/** How long a host found gone is not asked again by this copy of the Worker. */
const GONE_FOR_MS = 15_000;
/** The largest body kept for a second try: the host itself reads half of it at most. */
const KEPT_BYTES = 8 * 1024 * 1024;

const goneUntil = new Map<string, number>();

async function alive(env: Env): Promise<boolean> {
  try {
    const answer = await fetch(new URL("/api/health", env.ORIGIN), { redirect: "manual", signal: AbortSignal.timeout(ALIVE_WITHIN_MS) });
    // By what it says and not by ANSWERED: a host gone back to an older version is there too.
    return answer.ok && typeof ((await answer.json()) as { version?: unknown }).version === "string";
  } catch {
    return false;
  }
}

async function isGone(env: Env): Promise<boolean> {
  const until = goneUntil.get(env.ORIGIN);
  if (until === undefined) return false;
  if (Date.now() < until) return true;
  if (!(await alive(env))) {
    goneUntil.set(env.ORIGIN, Date.now() + GONE_FOR_MS);
    return true;
  }
  goneUntil.delete(env.ORIGIN);
  return false;
}

/** What the host answers, or null when it is not there to answer. */
async function fromHost(request: Request, env: Env): Promise<Response | null> {
  const leave = new AbortController();
  const asked = fetch(request, { signal: leave.signal }).then(
    (answer) => ({ answer }),
    (failure: unknown) => ({ failure }),
  );
  for (;;) {
    const heard = await Promise.race([asked, new Promise<null>((late) => setTimeout(late, ASK_AFTER_MS, null))]);
    if (heard === null) {
      if (await alive(env)) continue;
      leave.abort();
      return null;
    }
    if ("answer" in heard && (heard.answer.status < 500 || heard.answer.headers.has(ANSWERED))) return heard.answer;
    if (!(await alive(env))) return null;
    // It is there, and what stands between lost this one reply.
    if ("answer" in heard) return heard.answer;
    throw heard.failure;
  }
}

/** A test's spare is a second host on this machine. */
const testSpare = (env: Env): string | undefined => (loopbackHost(env) ? env.TEST_SPARE : undefined);

async function fromSpare(request: Request, env: Env): Promise<Response> {
  const test = testSpare(env);
  const { pathname, search } = new URL(request.url);
  try {
    const answer = await (test ? fetch(new Request(new URL(pathname + search, test), request)) : env.SPARE!.fetch(request));
    const marked = new Response(answer.body, answer);
    marked.headers.set(BY_THE_SPARE, "1");
    return marked;
  } catch {
    return Response.json({ error: "ParCAD cannot be reached for a moment. Nothing saved is lost: try again in a minute." }, { status: 503, headers: { "retry-after": "60" } });
  }
}

/** A build the host sends the spare by itself. The spare lets the host's key in and nobody else (spare/src/index.ts). */
export async function toSpare(request: Request, env: Env): Promise<Response> {
  return env.SPARE || testSpare(env) ? fromSpare(request, env) : new Response(null, { status: 404 });
}

/** Send `request`, already addressed to the host. */
export async function reach(request: Request, env: Env): Promise<Response> {
  if (!env.SPARE && !testSpare(env)) return fetch(request);
  if (await isGone(env)) return fromSpare(request, env);
  const length = Number(request.headers.get("content-length") ?? Number.NaN);
  const again = request.body === null || length <= KEPT_BYTES ? request.clone() : null;
  const answer = await fromHost(request, env);
  if (answer) {
    await again?.body?.cancel();
    return answer;
  }
  goneUntil.set(env.ORIGIN, Date.now() + GONE_FOR_MS);
  if (!again) return Response.json({ error: "ParCAD cannot be reached for a moment: send this again." }, { status: 503, headers: { "retry-after": "5" } });
  return fromSpare(again, env);
}
