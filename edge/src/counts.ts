/**
 * The edge's own daily totals, kept in its table under names from closed sets:
 * new accounts by the way they signed in, and the first request they took from
 * the page after it. A count, never an account or an address, as the privacy
 * notice says. `bun tools/counts.ts` reads them.
 */

import type { Env } from "./env";
import { adding } from "./page-counts";
import { FIRST_REQUESTS } from "./pages";
import type { Provider } from "./providers";

/** What a new account took from the page: one of its requests, or none. */
export const FIRST = [...FIRST_REQUESTS, "none"];

/** How long a day's totals are kept. */
const KEPT_S = 400 * 86_400;

/** The way back to the client, held while the page is on screen. */
const HELD_S = 15 * 60;

/** Adds one to `what` for the UTC day of `now`. Two at once can lose one: a total, not a ledger. */
export async function count(env: Env, what: string, now = Date.now()): Promise<void> {
  const key = `count:${new Date(now).toISOString().slice(0, 10)}:${what}`;
  const was = Number((await env.ACCOUNTS.get(key)) ?? "0");
  await env.ACCOUNTS.put(key, String(was + 1), { expirationTtl: KEPT_S });
}

/**
 * Counts how a sign-in ended, beside the pages' totals and not in KV, whose writes a sign-in needs: `failed` where
 * Google, GitHub, ChatGPT or this server did not manage it, never where the person gave up or typed a wrong code.
 * `resent` is a code that Cloudflare would not send and Resend was given, whatever came of the sign-in.
 * An alert is read from it (docs/HOSTING.md, "Alerts"). No count is worth a sign-in, so one that fails is let go.
 */
export async function countSignIn(env: Env, way: Provider | "email" | "test" | "server", ended: "done" | "failed" | "resent", now = Date.now()): Promise<void> {
  await adding(env, "sign_in", `${ended}_${way}`, now)?.run().catch(() => undefined);
}

/** Holds a finished sign-in's way back to its client; the token the page posts back. */
export async function holdReturn(env: Env, redirectTo: string): Promise<string> {
  const token = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  await env.ACCOUNTS.put(`heard-next:${token}`, redirectTo, { expirationTtl: HELD_S });
  return token;
}

/** Counts the request picked and gives back the way to the client, once; null for a token that has run out. */
export async function wayOn(env: Env, token: string, picked: string): Promise<string | null> {
  const key = `heard-next:${token}`;
  const next = await env.ACCOUNTS.get(key);
  if (!next) return null;
  await env.ACCOUNTS.delete(key);
  await count(env, `first:${FIRST.includes(picked) ? picked : "none"}`);
  return next;
}
