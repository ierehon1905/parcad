/**
 * Tells the page that waits to open a chat (`openingAChat`) that the app has finished connecting. The app
 * fetches its tokens from a server of its own, so only this edge sees both ends, and a chat opened before
 * that has no ParCAD in it.
 *
 * What is kept is the page's random id, for minutes. In D1, which a read finds as soon as it is written;
 * KV goes on answering "not there" for up to a minute after it has said so once.
 */

import type { Env } from "./env";

/** Longer than any page waits. */
const KEPT_MS = 15 * 60_000;

/** An id for a page this edge shows once. */
export const pageId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");

/** Marks the app of `page` as connected. No mark is worth a sign-in, so one that fails is let go and the page stops waiting by itself. */
export async function connected(env: Env, page: string, now = Date.now()): Promise<void> {
  if (!env.COUNTS) return;
  await env.COUNTS.batch([
    env.COUNTS.prepare("DELETE FROM connected WHERE at < ?1").bind(now - KEPT_MS),
    env.COUNTS.prepare("INSERT OR IGNORE INTO connected (page, at) VALUES (?1, ?2)").bind(page, now),
  ]).catch(() => undefined);
}

/** Whether the app of `page` has connected; true as well where that cannot be known, so that nobody waits for nothing. */
export async function hasConnected(env: Env, page: string): Promise<boolean> {
  if (!env.COUNTS) return true;
  try {
    return (await env.COUNTS.prepare("SELECT 1 FROM connected WHERE page = ?1").bind(page).first()) !== null;
  } catch {
    return true;
  }
}
