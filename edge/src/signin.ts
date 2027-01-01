/**
 * Everything that is not a signed-in `/mcp` request: the sign-in itself
 * (`/authorize` and the callbacks), and the few paths the host answers with no
 * account — its front page and icons, its health, and signed export links.
 *
 * One sign-in: GET /authorize shows the page (the library's consent handle
 * binds it to this browser); POST /authorize approves it and starts the chosen
 * way in; /callback/<way> ends with a verified address, which gets its
 * account and the client its code — unless the edge is invite-only and the
 * address is not listed. The access code, while it is set, is the one way in
 * that needs no callback: a right code signs in on the spot, as an account
 * opened for that sign-in alone.
 */

import { AuthorizationError, CimdFetchError, type AuthRequest } from "@cloudflare/workers-oauth-provider";

import { checkAccessCode, fingerprint, offered, reviewerAccount } from "./access";
import { accountFor, allowed, BadAddress, checkCode, looksLikeEmail, normal, pendingCode, sendCode, sendRefusal, sendsMail } from "./accounts";
import { type Env, perBrowser, testSignIn } from "./env";
import { assistantOffer, untouched } from "./forward";
import { hasConnected, pageId } from "./connected";
import { count, countSignIn, holdReturn, wayOn } from "./counts";
import { accessCode, type App, appOf, enterCode, inviteOnly, openingAChat, privacy, problem, signedInAlready, signIn, terms, welcome } from "./pages";
import { NoAddress, type Provider, authorizeUrl, configured, isProvider, verifiedEmail } from "./providers";
import { languageOf } from "./words";

const HOST_PATHS = new Set(["/", "/api/health", "/favicon.ico", "/favicon.svg", "/favicon-32.png", "/apple-touch-icon.png"]);

/** The scope a guest's refusal names beside `mcp`, so that whoever signs in from the middle of a chat goes straight back to it. */
export const MID_CHAT = "mid-chat";

/** Said in the address of the sign-in's first page when a site opened it in this browser, where a chat of it can open too. */
const FROM_SITE = "from-site";

/** What a sign-in carries through its way in; `back` is the page it started on. */
type Upstream =
  | { way: Provider; verifier: string; back: string }
  | { way: "email"; email: string; back: string }
  | { way: "test"; email: string; back: string };

function html(body: string, status = 200, headers = new Headers()): Response {
  headers.set("content-type", "text/html; charset=utf-8");
  return new Response(body, { status, headers });
}

function redirect(to: string, headers = new Headers()): Response {
  headers.set("location", to);
  return new Response(null, { status: 302, headers });
}

/** The library's errors, rendered or sent back to the client as it says is safe. */
function failed(error: unknown): Response {
  if (error instanceof AuthorizationError) {
    return error.redirectTo ? redirect(error.redirectTo) : html(problem("This sign-in cannot go on", error.description), 400);
  }
  if (error instanceof CimdFetchError) {
    return html(problem("The app could not be identified", "Its client document could not be fetched."), 400);
  }
  throw error;
}

async function showSignIn(request: Request, env: Env): Promise<Response> {
  const auth: AuthRequest = await env.OAUTH_PROVIDER.parseAuthRequest(request);
  // Described before the consent begins: a failed client lookup then leaves nothing in KV.
  const described = await env.OAUTH_PROVIDER.describeConsent(auth);
  const consent = await env.OAUTH_PROVIDER.beginConsent(auth);
  const url = new URL(request.url);
  // An app outside the browser opens this page from no site at all, and wants its person back rather than a chat here.
  if (request.headers.get("sec-fetch-site") === "cross-site") url.searchParams.set(FROM_SITE, "1");
  const page = signIn({
    handle: consent.handle,
    back: url.pathname + url.search,
    client: described.clientName,
    domain: described.clientDomain,
    google: configured(env, "google"),
    github: configured(env, "github"),
    chatgpt: configured(env, "chatgpt"),
    email: sendsMail(env) || testSignIn(env),
    access: offered(env),
    test: testSignIn(env),
  }, languageOf(request));
  return html(page, 200, consent.headers);
}

/** A body that is no form at all, which no page of ours posts: refused as the sender's mistake. */
const NO_FORM = () => html(problem("This sign-in cannot go on", "Go back to your app and start it again."), 400);

async function startSignIn(request: Request, env: Env): Promise<Response> {
  const language = languageOf(request);
  const say = language.words;
  const form = await request.formData().catch(() => undefined);
  if (!form) return NO_FORM();
  const handle = String(form.get("handle") ?? "");
  const method = String(form.get("method") ?? "");
  const back = String(form.get("back") ?? "");
  if (method === "deny") {
    const denied = await env.OAUTH_PROVIDER.denyConsent(request, handle);
    return new Response(null, { status: 302, headers: denied.headers });
  }
  if (method === "access-code" && offered(env)) return await withAccessCode(request, env, form, handle, back);
  const email = normal(String(form.get("email") ?? ""));
  if ((method === "email" || method === "test") && !looksLikeEmail(email)) {
    return html(problem(say.notAddress, say.notAddressWhy, language), 400);
  }
  if (method === "email") {
    const refusal = await sendRefusal(env, email, language);
    if (refusal) return html(problem(say.noCode, refusal, language), 429);
  }
  if (method === "test" && !testSignIn(env)) return html(problem("Not available", "The test sign-in runs locally only."), 404);
  if (isProvider(method) && !configured(env, method)) {
    return html(problem("Not available", `Sign-in with ${method} is not set up on this server.`), 404);
  }
  if (!isProvider(method) && !["email", "test"].includes(method)) return html(problem("Unknown way in", method), 400);

  const approved = await env.OAUTH_PROVIDER.approveConsent(request, handle);
  if (isProvider(method)) {
    const verifier = crypto.randomUUID() + crypto.randomUUID();
    const data: Upstream = { way: method, verifier, back };
    const upstream = await env.OAUTH_PROVIDER.beginUpstream(approved.request, { data, headers: approved.headers });
    try {
      return redirect(await authorizeUrl(env, method, upstream.state, verifier), upstream.headers);
    } catch (error) {
      await countSignIn(env, method, "failed");
      return html(problem("Sign-in did not go through", (error as Error).message), 502, upstream.headers);
    }
  }
  const data: Upstream = method === "email" ? { way: "email", email, back } : { way: "test", email, back };
  const upstream = await env.OAUTH_PROVIDER.beginUpstream(approved.request, { data, headers: approved.headers });
  if (method === "test") return redirect(`/callback/test?state=${encodeURIComponent(upstream.state)}`, upstream.headers);
  try {
    await sendCode(env, email, upstream.state, back, siteOf(approved.request.redirectUri), language);
  } catch (error) {
    if (error instanceof BadAddress) return html(problem(say.noCode, say.addressRefused, language), 400, upstream.headers);
    await countSignIn(env, "email", "failed");
    return html(problem(say.noCode, say.mailSilent, language), 502, upstream.headers);
  }
  return html(enterCode(upstream.state, email, back, language), 200, upstream.headers);
}

/** The site a client sends people back to; "" for an app on the person's own machine. */
function siteOf(redirectUri: string): string {
  const { protocol, origin } = new URL(redirectUri);
  return protocol === "https:" ? origin : "";
}

/** Like the consent page, never framed or cached: it is where the code is typed. */
const UNFRAMED = { "cache-control": "no-store", "content-security-policy": "frame-ancestors 'none'", "x-frame-options": "DENY" };

/** The access code's form, then, for the right code, an account of the sign-in's own. */
async function withAccessCode(request: Request, env: Env, form: FormData, handle: string, back: string): Promise<Response> {
  const typed = form.get("code");
  if (typed === null) return html(accessCode(handle, back), 200, new Headers(UNFRAMED));
  const verdict = await checkAccessCode(env, String(typed));
  if (verdict === "locked") return html(problem("Too many tries", "Too many wrong codes in the last hour. Try again later."), 429);
  if (verdict === "wrong") return html(accessCode(handle, back, "That code is not right."), 400, new Headers(UNFRAMED));
  const approved = await env.OAUTH_PROVIDER.approveConsent(request, handle);
  const account = reviewerAccount();
  const { redirectTo } = await env.OAUTH_PROVIDER.completeAuthorization({
    request: approved.request,
    userId: account,
    metadata: {},
    scope: approved.request.scope,
    props: { account, access: await fingerprint(env) },
  });
  return redirect(redirectTo, approved.headers);
}

/** The last step of every way in: an address, then an account and a code for the client. */
async function finish(request: Request, env: Env, way: string): Promise<Response> {
  const url = new URL(request.url);
  const language = languageOf(request);
  const say = language.words;
  if (way === "email") {
    const state = url.searchParams.get("state") ?? "";
    const verdict = await checkCode(env, state, url.searchParams.get("code") ?? "");
    if (verdict === "wrong") {
      const pending = await pendingCode(env, state);
      if (pending) return html(enterCode(state, pending.email, pending.back, language, say.wrongCode), 400);
    }
    if (typeof verdict === "object") return html(signedInAlready(verdict.site, language), 200, new Headers(UNFRAMED));
    if (verdict !== "ok") return html(problem(say.codeOver, say.codeOverWhy, language), 400);
  }
  const resumed = await env.OAUTH_PROVIDER.finishUpstream<Upstream>(request);
  const data = resumed.data;
  if (data.way !== way) return html(problem("This sign-in cannot go on", "It came back by another way than it left."), 400);

  let email: string;
  if ("verifier" in data) {
    const code = url.searchParams.get("code");
    const refused = url.searchParams.get("error");
    if (!code && refused && refused !== "access_denied") {
      await countSignIn(env, data.way, "failed");
      return html(problem("Sign-in did not go through", refused), 400, resumed.headers);
    }
    if (!code) return html(problem(say.cancelled, "", language), 400, resumed.headers);
    try {
      email = normal(await verifiedEmail(env, data.way, code, data.verifier));
    } catch (error) {
      if (!(error instanceof NoAddress)) await countSignIn(env, data.way, "failed");
      return html(problem("Sign-in did not go through", (error as Error).message), 400, resumed.headers);
    }
  } else {
    email = data.email;
  }
  if (!(await allowed(env, email))) return html(inviteOnly(email, data.back), 403, resumed.headers);
  const { account, created } = await accountFor(env, email);
  const app = created ? firstStop(resumed.request, data.back) : null;
  const token = pageId();
  const { redirectTo } = await env.OAUTH_PROVIDER.completeAuthorization({
    request: resumed.request,
    userId: account,
    metadata: {},
    scope: resumed.request.scope,
    // A page shows its user which account is open; an AI client is never given the address (the privacy notice says so).
    props: { account, ...(perBrowser(env, resumed.request.clientId) ? { email } : {}), ...(app?.opens?.typed === false ? { waiting: token } : {}) },
    // The default ends the account's earlier sign-ins through this client: right for an app that keeps one token, and a sign-out of the laptop by the phone for a page.
    revokeExistingGrants: !perBrowser(env, resumed.request.clientId),
  });
  await countSignIn(env, data.way, "done");
  if (!created) return redirect(redirectTo, resumed.headers);
  await count(env, `signup:${way}`);
  if (!app) return redirect(redirectTo, resumed.headers);
  // A new account is offered a first request on the way back; the pick is counted and not kept with the account.
  const headers = new Headers(resumed.headers);
  for (const [name, value] of Object.entries(UNFRAMED)) headers.set(name, value);
  await holdReturn(env, token, redirectTo);
  return html(welcome(token, app, language), 200, headers);
}

/** The app a new account is offered a first request for; null when there is no chat to take it to, or the person came from one. */
function firstStop({ clientId, scope }: AuthRequest, back: string): App | null {
  const app = appOf(clientId);
  if (!app || scope.includes(MID_CHAT)) return null;
  // Pasting is on the way to a chat that opens here; for an app outside this browser it is a step of its own.
  const here = app.opens?.typed || new URLSearchParams(back.split("?")[1]).has(FROM_SITE);
  return here ? app : { ...app, opens: undefined };
}

/** The page a chat opens from once its app has connected, and what that page asks meanwhile. */
async function chatPage(request: Request, env: Env, url: URL): Promise<Response> {
  if (url.pathname === "/chat") return html(openingAChat(url.searchParams.has("copied"), languageOf(request)), 200, new Headers(UNFRAMED));
  return new Response(null, { status: (await hasConnected(env, url.searchParams.get("t") ?? "")) ? 204 : 202, headers: { "cache-control": "no-store" } });
}

/** The first request a new account picked, counted; then on to the client the sign-in was for. */
async function pickedFirst(request: Request, env: Env): Promise<Response> {
  const form = await request.formData().catch(() => undefined);
  if (!form) return NO_FORM();
  const next = await wayOn(env, String(form.get("t") ?? ""), String(form.get("a") ?? ""));
  if (!next) {
    const language = languageOf(request);
    return html(problem(language.words.pageOver, language.words.pageOverWhy, language), 400);
  }
  return redirect(next);
}

/** OpenAI's check that this domain is ours: the token its portal issued, alone and as plain text. */
function openaiChallenge(env: Env): Response {
  const token = env.OPENAI_APPS_CHALLENGE?.trim();
  if (!token) return new Response("not found", { status: 404 });
  return new Response(token, { headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" } });
}

export async function pages(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  if (path === "/.well-known/openai-apps-challenge" && ["GET", "HEAD"].includes(request.method)) return openaiChallenge(env);
  if (HOST_PATHS.has(path) || (path.startsWith("/api/exports/") && url.searchParams.has("sig"))) {
    return untouched(request, env);
  }
  if (path === "/assistant" && request.method === "GET") return assistantOffer(env);
  try {
    if (path === "/privacy" && request.method === "GET") return html(privacy(!env.ASSISTANT ? "none" : env.ASSISTANT_ELSEWHERE === "1" ? "anthropic-and-elsewhere" : "anthropic"));
    if (path === "/terms" && request.method === "GET") return html(terms());
    if (path === "/authorize" && request.method === "GET") return await showSignIn(request, env);
    if (path === "/authorize" && request.method === "POST") return await startSignIn(request, env);
    const callback = /^\/callback\/(google|github|chatgpt|email|test)$/.exec(path);
    if (callback && request.method === "GET") return await finish(request, env, callback[1]);
    if (["/chat", "/chat/ready"].includes(path) && request.method === "GET") return await chatPage(request, env, url);
    // A page opened before this version was deployed posts to /heard.
    if (["/welcome", "/heard"].includes(path) && request.method === "POST") return await pickedFirst(request, env);
  } catch (error) {
    // What a client or a stranger sent wrong is answered in `failed`; the rest is this server's.
    if (!(error instanceof AuthorizationError || error instanceof CimdFetchError)) await countSignIn(env, "server", "failed");
    return failed(error);
  }
  return new Response("not found", { status: 404 });
}
