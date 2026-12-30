/**
 * Who may sign in, which account an address opens, and the codes a sign-in
 * by email waits on. All of it lives in the ACCOUNTS namespace:
 * `allow:<email>`, `email:<email>` → account id, `code:<state>`, and the
 * send counters. The host never sees an address: only the account id travels.
 *
 * Sign-up is open: every verified address gets an account, and the host's
 * per-account limits are what hold it. INVITE_ONLY=1 turns that into a list,
 * the switch for a box under load or under abuse. An account is shut out on
 * the host with --revoked, which outlasts any sign-in: the address opens the
 * same account id again.
 */

import { countSignIn } from "./counts";
import type { Env } from "./env";
import { testSignIn } from "./env";
import { codeMail } from "./mail";
import { ENGLISH, type Language } from "./words";

/** What Cloudflare answers about the address itself; the rest is about the service. */
const ADDRESS_REFUSED = new Set(["E_VALIDATION_ERROR", "E_RECIPIENT_SUPPRESSED"]);

const CODE_TTL_S = 600;
const CODE_TRIES = 5;
const SENDS_PER_HOUR = 10;

export const normal = (email: string): string => email.trim().toLowerCase();

/** A plausible address: one @, a dot in the domain, no spaces. Delivery is the real check. */
export const looksLikeEmail = (email: string): boolean => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) && email.length <= 254;

export async function allowed(env: Env, email: string): Promise<boolean> {
  if (env.INVITE_ONLY !== "1") return true;
  const listed = (env.ALLOW_EMAILS ?? "").split(",").map(normal).filter(Boolean);
  return listed.includes(email) || (await env.ACCOUNTS.get(`allow:${email}`)) !== null;
}

/**
 * The account `email` opens, made on its first sign-in: `u-` and ten random
 * base32 letters, so the id says nothing about the address. An operator maps
 * an address to an existing account by writing `email:<address>` first.
 */
export async function accountFor(env: Env, email: string): Promise<{ account: string; created: boolean }> {
  const key = `email:${email}`;
  const known = await env.ACCOUNTS.get(key);
  if (known) return { account: known, created: false };
  const alphabet = "abcdefghijklmnopqrstuvwxyz234567";
  const id = `u-${Array.from(crypto.getRandomValues(new Uint8Array(10)), (b) => alphabet[b % 32]).join("")}`;
  await env.ACCOUNTS.put(key, id);
  return { account: id, created: true };
}

async function sha256(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** `Name <address>`, as MAIL_FROM is written, in the two halves Cloudflare takes; a bare address stays one. */
function sender(from: string): string | EmailAddress {
  const [, name, email] = /^(.*\S)\s*<([^>]+)>$/.exec(from) ?? [];
  return name && email ? { name, email } : from;
}

/** Whether this server has a way to send mail. */
export const sendsMail = (env: Env): boolean => Boolean(env.EMAIL || env.RESEND_API_KEY);

/** Why a code cannot be sent to `email` now, or null when one can. */
export async function sendRefusal(env: Env, email: string, { words: say }: Language = ENGLISH): Promise<string | null> {
  if (await env.ACCOUNTS.get(`sent-minute:${email}`)) {
    return say.codeJustSent;
  }
  if (Number((await env.ACCOUNTS.get(`sent-hour:${email}`)) ?? "0") >= SENDS_PER_HOUR) {
    return say.codesSpent;
  }
  if (!sendsMail(env) && !testSignIn(env)) {
    return "Sign-in by email is not set up on this server yet. Use another way in.";
  }
  return null;
}

/** A code waiting under `state`: its hash, the tries spent, and what the page around it shows. */
interface Pending {
  hash: string;
  tries: number;
  email: string;
  back: string;
  /** The site the sign-in was for, or "" where it has none to open. */
  site: string;
  /** The code has signed someone in; kept so that a second press is told so. */
  used?: true;
}

/** The mail service answered, and does not take the address it was given: the person's to correct, and nothing is broken. */
export class BadAddress extends Error {}

/** Send a six-digit code for the sign-in waiting under `state`; `back` is its sign-in page. */
export async function sendCode(env: Env, email: string, state: string, back: string, site: string, language: Language = ENGLISH): Promise<void> {
  const code = String(crypto.getRandomValues(new Uint32Array(1))[0] % 1_000_000).padStart(6, "0");
  const pending: Pending = { hash: await sha256(code), tries: 0, email, back, site };
  await env.ACCOUNTS.put(`code:${state}`, JSON.stringify(pending), { expirationTtl: CODE_TTL_S });
  await env.ACCOUNTS.put(`sent-minute:${email}`, "1", { expirationTtl: 60 });
  const sent = Number((await env.ACCOUNTS.get(`sent-hour:${email}`)) ?? "0");
  await env.ACCOUNTS.put(`sent-hour:${email}`, String(sent + 1), { expirationTtl: 3600 });
  if (!sendsMail(env)) {
    console.log(`parcad-edge: sign-in code for ${email}: ${code}`);
    return;
  }
  const mail = codeMail(code, env.PUBLIC_HOST, language);
  if (env.EMAIL) {
    const refused = await env.EMAIL.send({ from: sender(env.MAIL_FROM ?? ""), to: email, ...mail }).then(() => null, (error: { code?: string }) => error.code ?? "no code");
    if (!refused) return;
    console.log(`parcad-edge: Cloudflare did not take a sign-in code: ${refused}`);
    if (!env.RESEND_API_KEY) {
      if (ADDRESS_REFUSED.has(refused)) throw new BadAddress("the mail service does not take this address");
      throw new Error(`the mail service answered ${refused}`);
    }
    if (!ADDRESS_REFUSED.has(refused)) await countSignIn(env, "email", "resent");
  }
  const sentMail = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: { authorization: `Bearer ${env.RESEND_API_KEY}`, "content-type": "application/json" },
    body: JSON.stringify({
      from: env.MAIL_FROM,
      to: [email],
      ...mail,
    }),
  });
  if (sentMail.status === 422) throw new BadAddress("the mail service does not take this address");
  if (!sentMail.ok) throw new Error(`the mail service answered ${sentMail.status}`);
}

/** The address and sign-in page of a code still waiting under `state`. */
export async function pendingCode(env: Env, state: string): Promise<{ email: string; back: string } | null> {
  const stored = await env.ACCOUNTS.get<Pending>(`code:${state}`, "json");
  return stored && { email: stored.email, back: stored.back };
}

/** Whether `code` is the one sent for `state`: `ok` uses it up, five wrong tries end it, and `used` had signed them in before. */
export async function checkCode(env: Env, state: string, code: string): Promise<"ok" | "wrong" | "gone" | { used: true; site: string }> {
  const key = `code:${state}`;
  const stored = await env.ACCOUNTS.get<Pending>(key, "json");
  if (!stored) return "gone";
  const right = stored.hash === (await sha256(code.trim()));
  if (stored.used) return right ? { used: true, site: stored.site } : "gone";
  if (right) {
    await env.ACCOUNTS.put(key, JSON.stringify({ ...stored, used: true }), { expirationTtl: CODE_TTL_S });
    return "ok";
  }
  if (stored.tries + 1 >= CODE_TRIES) {
    await env.ACCOUNTS.delete(key);
    return "gone";
  }
  await env.ACCOUNTS.put(key, JSON.stringify({ ...stored, tries: stored.tries + 1 }), { expirationTtl: CODE_TTL_S });
  return "wrong";
}
