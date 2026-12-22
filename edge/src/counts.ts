/**
 * The edge's own daily totals, kept in its table under names from closed sets:
 * new accounts by the way they signed in, and their answers to "Where did you
 * hear about ParCAD?". A count, never an account or an address, as the privacy
 * notice says. `bun tools/counts.ts` reads them.
 */

import type { Env } from "./env";

/** The answers offered, in the order the page shows them. */
export const HEARD = {
  app_directory: "Claude's or ChatGPT's directory",
  website: "parcad.dev",
  search: "A search engine",
  social: "X, YouTube or Reddit",
  mcp_list: "A list of MCP servers",
  friend: "A friend or colleague",
  other: "Somewhere else",
} as const;

export type Answer = keyof typeof HEARD | "skipped";

const isAnswer = (text: string): text is Answer => text === "skipped" || Object.hasOwn(HEARD, text);

/** How long a day's totals are kept. */
const KEPT_S = 400 * 86_400;

/** The way back to the client, held while the question is on screen. */
const HELD_S = 15 * 60;

/** Adds one to `what` for the UTC day of `now`. Two at once can lose one: a total, not a ledger. */
export async function count(env: Env, what: string, now = Date.now()): Promise<void> {
  const key = `count:${new Date(now).toISOString().slice(0, 10)}:${what}`;
  const was = Number((await env.ACCOUNTS.get(key)) ?? "0");
  await env.ACCOUNTS.put(key, String(was + 1), { expirationTtl: KEPT_S });
}

/** Holds a finished sign-in's way back to its client; the token the question page posts back. */
export async function holdReturn(env: Env, redirectTo: string): Promise<string> {
  const token = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  await env.ACCOUNTS.put(`heard-next:${token}`, redirectTo, { expirationTtl: HELD_S });
  return token;
}

/** Counts `answer` and gives back the way to the client, once; null for a token that has run out. */
export async function answered(env: Env, token: string, answer: string): Promise<string | null> {
  const key = `heard-next:${token}`;
  const next = await env.ACCOUNTS.get(key);
  if (!next) return null;
  await env.ACCOUNTS.delete(key);
  if (isAnswer(answer)) await count(env, `heard:${answer}`);
  return next;
}
