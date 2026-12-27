/**
 * What the automatic check of shared parts has to say (`parcad shared check`,
 * crates/parcad-host/src/shared/check.rs), put into words and sent to the
 * developer's chat as a report is. The check sends fields and not a text: the
 * command the developer pastes is written here, from a name held to its
 * letters and a reason of our own, never from what the model said.
 * docs/HOSTING.md, "Checking shared parts".
 */

import type { Env } from "./env";
import { toDeveloper } from "./feedback";

export const CHECKED_PATH = "/p/checked";
/** A message at its longest is under 2 KB. */
const BYTES = 8 * 1024;
const SLUG = /^[a-z0-9-]{12,60}$/;

/** `Rule` in crates/parcad-host/src/shared/check/question.rs: as the developer reads it, and as the owner would. */
export const RULES: Record<string, { says: string; why: string }> = {
  none: { says: "none named", why: "It breaks the terms of use." },
  weapon: { says: "a weapon or a part of one", why: "It is a weapon or a part of one." },
  dangerous: { says: "dangerous or illegal", why: "It is dangerous or illegal." },
  copied: { says: "someone else's work", why: "It copies someone's work." },
  personal: { says: "someone's personal details", why: "It shows someone's personal details." },
  sexual: { says: "sexual", why: "It shows sexual content." },
  hateful: { says: "hateful", why: "It shows hateful content." },
};

const digest = async (text: string): Promise<ArrayBuffer> => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));

async function isOurs(request: Request, key: string): Promise<boolean> {
  const given = request.headers.get("authorization") ?? "";
  return crypto.subtle.timingSafeEqual(await digest(given), await digest(`Bearer ${key}`));
}

/** 204 once the message is in the chat. Without the secret SHARED_CHECK_KEY the path does not exist. */
export async function checked(request: Request, env: Env): Promise<Response> {
  const key = env.SHARED_CHECK_KEY?.trim();
  if (!key) return new Response(null, { status: 404 });
  if (request.method !== "POST") return new Response(null, { status: 405, headers: { allow: "POST" } });
  if (!(await isOurs(request, key))) return new Response("The key is not SHARED_CHECK_KEY.", { status: 401 });
  if (!(Number(request.headers.get("content-length") ?? "NaN") <= BYTES)) return new Response(null, { status: 413 });
  const text = written(await request.json().catch(() => null), new URL(request.url).origin);
  if (text === null) return new Response("The edge knows no such message of the check.", { status: 400 });
  return new Response(null, { status: (await toDeveloper(env, text)) ? 204 : 503 });
}

const oneLine = (text: unknown, most: number): string => (typeof text === "string" ? text : "").replace(/\s+/g, " ").trim().slice(0, most);

/** The message in words, or null for one that is not the check's. */
export function written(said: any, site: string): string | null {
  if (said?.about === "spent" && (said.over === "day" || said.over === "month") && typeof said.usd === "number") {
    return [
      "ParCAD · the check of shared parts is out of money",
      "",
      `The $${said.usd} for this ${said.over} is spent. Parts shared from now on wait unchecked until the next ${said.over}, UTC.`,
    ].join("\n");
  }
  if (said?.about === "silent" && typeof said.hours === "number") {
    return [
      "ParCAD · the check of shared parts gets no answer",
      "",
      `The model's service has not answered for ${said.hours} hours. Shared parts wait unchecked, and the check keeps trying.`,
      `The last answer: ${oneLine(said.why, 300)}`,
    ].join("\n");
  }
  if (said?.about !== "part" || typeof said.slug !== "string" || !SLUG.test(said.slug)) return null;
  if (typeof said.rule !== "string" || !Object.hasOwn(RULES, said.rule)) return null;
  const rule = RULES[said.rule];
  const what = said.closed ? "closed a shared part" : said.verdict === "breaks" ? "found a shared part that breaks a rule" : "is unsure about a shared part";
  const next = said.closed
    ? ["It was closed at once, and its owner reads that sentence. To put it back:", `docker exec parcad parcad shared put-back /data/tenants ${said.slug}`]
    : ["It is open. To take it down, with a reason its owner will read:", `docker exec parcad parcad shared take-down /data/tenants ${said.slug} --why "${rule.why}"`];
  return [`ParCAD · the check ${what}`, "", `${site}/p/${said.slug}`, "", `Rule: ${rule.says}`, `Claude: ${oneLine(said.reason, 300)}`, "", ...next].join("\n");
}
