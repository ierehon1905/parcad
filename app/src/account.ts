/**
 * ParCAD web signed in to a hosted ParCAD: the account an agent builds parts
 * in, reached from the page.
 *
 * The page is an OAuth public client of the hosted server's edge (`edge/`): it
 * reads the server's metadata (RFC 8414), names itself by its metadata document
 * where the server takes one and registers where it does not (RFC 7591), and
 * signs in by authorization code with PKCE for the resource `/mcp` (RFC 8707).
 * The token then opens the routes behind the window at `/mcp/api/<route>`,
 * which the edge forwards to the host's `/api/<route>`.
 *
 * Tokens are kept in this browser, so each browser signs in for itself. Whether
 * the page is signed in is read once, as it loads: signing in comes back by a
 * navigation and signing out reloads, so no call changes host halfway.
 */

/** Everything of the browser this module touches, so a test can stand in for it. */
export interface Browser {
  fetch(url: string, init?: RequestInit): Promise<Response>;
  /** Where the tokens stay: `localStorage`. */
  kept: Pick<Storage, "getItem" | "setItem" | "removeItem">;
  /** Where a sign-in in flight waits for its return: `sessionStorage`. */
  passing: Pick<Storage, "getItem" | "setItem" | "removeItem">;
  /** The page's own address with no query: the redirect a sign-in returns to. */
  home: string;
  /** The address the page was loaded by. */
  here(): URL;
  /** Leave for `url`. */
  go(url: string): void;
  /** Rewrite the address bar without loading anything. */
  settle(url: string): void;
  /** Run `work` while no other tab runs one under `name`. */
  alone<T>(name: string, work: () => Promise<T>): Promise<T>;
  now(): number;
}

/** What a sign-in takes along, for the page that returns. */
export interface Carried {
  /** `copy`: the browser's own parts become the account's. `edits`: an account's part comes back with changes the ended sign-in could not save. */
  as: "copy" | "edits";
  /** The open part as the editor held it, saved or not; absent when none was open. */
  open?: { name: string; script: string };
  /** What was typed for the assistant, when the sign-in was the way to have it built. */
  ask?: string;
  /** The link of a shared part, when the sign-in was the way to take a copy of it. */
  copy?: string;
}

/** A signed-in page's way to its account. */
export interface Account {
  /** The hosted server's name, as the page shows it. */
  host: string;
  /** One of the window's routes, as the account. */
  request(route: string, init: RequestInit): Promise<Response>;
  /** The address the user signed in with, as the server tells the page; null for a sign-in that carries none. */
  who(): Promise<string | null>;
  /** A route that streams server-sent events, kept open until the returned function is called. */
  events(route: string, onMessage: (data: string) => void): () => void;
  /** Call `listener` once the sign-in has ended and only signing in again will open the account. */
  onEnded(listener: () => void): void;
  /** What the sign-in brought, until `settle` says the page has it. */
  carried(): Carried | null;
  settle(): void;
  /** The digests of the browser's parts already copied to the account, which a later sign-in leaves alone. */
  brought(): string[];
  bring(sources: string[]): void;
  /** End the sign-in here and on the server, and load the page signed out. */
  signOut(): Promise<void>;
}

/** The sign-in is over: every later request fails the same way until the user signs in again. */
export class SignInEnded extends Error {}

const KEPT = "parcad.account";
/** What else this browser keeps for the person signed in, and forgets with the sign-in: the conversation with the assistant (assistant.ts). */
export const KEPT_WITH_IT = "parcad.assistant";
const CLIENT = "parcad.account.client";
const PENDING = "parcad.account.signing-in";
const CARRIED = "parcad.account.carried";
const BROUGHT = "parcad.account.brought";
const REFRESH_LOCK = "parcad.account.refresh";

/** A token this close to its expiry is renewed before it is sent. */
const RENEW_WITHIN_MS = 60_000;
const RECONNECT_MS = 2_000;

interface Endpoints {
  issuer: string;
  token: string;
  revocation?: string;
}

interface Kept extends Endpoints {
  server: string;
  client: string;
  access: string;
  refresh?: string;
  /** Milliseconds since the epoch. */
  expires: number;
  /** The signed-in address once asked for; null when the server has none to give. */
  email?: string | null;
}

interface Pending extends Endpoints {
  server: string;
  client: string;
  state: string;
  verifier: string;
}

/** A client this browser registered, until the server forgets it. */
interface Registered {
  server: string;
  redirect: string;
  client: string;
  /** Milliseconds since the epoch; null when the registration does not expire. */
  expires: number | null;
}

interface Metadata {
  issuer: string;
  authorization_endpoint: string;
  token_endpoint: string;
  revocation_endpoint?: string;
  registration_endpoint?: string;
  client_id_metadata_document_supported?: boolean;
}

interface Tokens {
  access_token: string;
  refresh_token?: string;
  expires_in: number;
}

const read = <T>(storage: Browser["kept"], key: string): T | null => {
  try {
    return JSON.parse(storage.getItem(key) ?? "null") as T | null;
  } catch {
    return null;
  }
};

const form = (fields: Record<string, string>): RequestInit => ({
  method: "POST",
  headers: { "content-type": "application/x-www-form-urlencoded" },
  body: new URLSearchParams(fields).toString(),
});

const base64url = (bytes: Uint8Array): string =>
  btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");

const random = (): string => base64url(crypto.getRandomValues(new Uint8Array(32)));

const resource = (server: string): string => `${server}/mcp`;

/** What an OAuth error reply says went wrong, in its own words where it has any. */
async function refusal(response: Response): Promise<string> {
  const body = (await response.json().catch(() => null)) as { error?: string; error_description?: string } | null;
  return body?.error_description ?? body?.error ?? `status ${response.status}`;
}

/** The real browser. */
export function browser(home: string): Browser {
  return {
    fetch: (url, init) => fetch(url, init),
    kept: localStorage,
    passing: sessionStorage,
    home,
    here: () => new URL(location.href),
    go: (url) => location.assign(url),
    settle: (url) => history.replaceState(history.state, "", url),
    alone: <T>(name: string, work: () => Promise<T>) => (navigator.locks ? (navigator.locks.request(name, work) as Promise<T>) : work()),
    now: () => Date.now(),
  };
}

/**
 * The account this page is signed in to on `server`, or null when it is not.
 *
 * A page that has just come back from the sign-in is signed in from this call
 * on: its first request waits for the code to become a token.
 */
export function signedIn(server: string, env: Browser): Account | null {
  const here = env.here();
  const pending = read<Pending>(env.passing, PENDING);
  const standing = () => {
    if (read<Kept>(env.kept, KEPT)?.server === server) return account(server, env, Promise.resolve());
    // Nobody signed in, so the part that was to come along is still where it was.
    env.passing.removeItem(CARRIED);
    return null;
  };
  if (pending?.server !== server || here.searchParams.get("state") !== pending.state) return standing();

  // The code is spent by the exchange below; a reload must not offer it again.
  env.passing.removeItem(PENDING);
  env.settle(env.home);
  const code = here.searchParams.get("code");
  const issuer = here.searchParams.get("iss");
  // Declined at the sign-in page, or answered by a server other than the one asked (RFC 9207).
  if (!code || (issuer !== null && issuer !== pending.issuer)) return standing();
  return account(server, env, exchange(pending, code, env));
}

async function exchange(pending: Pending, code: string, env: Browser): Promise<void> {
  const response = await env.fetch(pending.token, form({
    grant_type: "authorization_code",
    code,
    redirect_uri: env.home,
    client_id: pending.client,
    code_verifier: pending.verifier,
    resource: resource(pending.server),
  }));
  if (!response.ok) {
    throw new SignInEnded(`the sign-in to ${new URL(pending.server).host} did not finish (${await refusal(response)}): sign in again`);
  }
  keep(env, pending, pending.server, pending.client, (await response.json()) as Tokens);
}

function keep(env: Browser, endpoints: Endpoints, server: string, client: string, tokens: Tokens, before?: Kept): Kept {
  const kept: Kept = {
    issuer: endpoints.issuer,
    token: endpoints.token,
    revocation: endpoints.revocation,
    server,
    client,
    access: tokens.access_token,
    refresh: tokens.refresh_token ?? before?.refresh,
    expires: env.now() + tokens.expires_in * 1000,
    email: before?.email,
  };
  env.kept.setItem(KEPT, JSON.stringify(kept));
  return kept;
}

function account(server: string, env: Browser, arrived: Promise<void>): Account {
  const host = new URL(server).host;
  let ended: SignInEnded | null = null;
  const listeners: (() => void)[] = [];
  // A sign-in that did not finish is the first request's error to report, and never an unhandled one.
  arrived.catch(() => {});

  const end = (reason: string): SignInEnded => {
    env.kept.removeItem(KEPT);
    env.kept.removeItem(KEPT_WITH_IT);
    ended = new SignInEnded(reason);
    for (const listener of listeners.splice(0)) listener();
    return ended;
  };

  const kept = (): Kept => {
    const now = read<Kept>(env.kept, KEPT);
    if (now?.server === server) return now;
    throw ended ?? end(`this browser is no longer signed in to ${host}: sign in again`);
  };

  /** A token newer than `stale`: another tab's, when one has renewed already. */
  const renewed = (stale: string): Promise<string> =>
    env.alone(REFRESH_LOCK, async () => {
      const now = kept();
      if (now.access !== stale) return now.access;
      if (!now.refresh) throw end(`the sign-in to ${host} has run out: sign in again`);
      const response = await env.fetch(now.token, form({
        grant_type: "refresh_token",
        refresh_token: now.refresh,
        client_id: now.client,
        resource: resource(server),
      }));
      // A server that is down has refused nothing: the sign-in stands, and the next request tries again.
      if (response.status >= 500) throw new Error(`${host} is not answering (${response.status})`);
      if (!response.ok) throw end(`the sign-in to ${host} has ended (${await refusal(response)}): sign in again`);
      return keep(env, now, server, now.client, (await response.json()) as Tokens, now).access;
    });

  const token = async (): Promise<string> => {
    if (ended) throw ended;
    try {
      await arrived;
    } catch (failed) {
      throw failed instanceof SignInEnded ? (ended ?? end(failed.message)) : failed;
    }
    const now = kept();
    return now.expires - env.now() < RENEW_WITHIN_MS && now.refresh ? renewed(now.access) : now.access;
  };

  /** `path` under the resource the token is bound to, with a token renewed once if the server refuses the first. */
  const call = async (path: string, init: RequestInit): Promise<Response> => {
    const send = (bearer: string) =>
      env.fetch(`${server}/mcp/${path}`, { ...init, headers: { ...(init.headers as Record<string, string>), authorization: `Bearer ${bearer}` } });
    const first = await token();
    const response = await send(first);
    return response.status === 401 ? send(await renewed(first)) : response;
  };
  const request = (route: string, init: RequestInit) => call(`api/${route}`, init);

  return {
    host,
    request,
    async who() {
      // What this browser was told before needs no server: a page loaded with no network still knows whose it is.
      if (!ended) await arrived.catch(() => {});
      const known = ended ? undefined : read<Kept>(env.kept, KEPT);
      if (known?.server === server && known.email !== undefined) return known.email;
      await token();
      const response = await call("account", { method: "GET" });
      // An edge from before it told a page who is signed in: nothing to show, and worth asking again later.
      if (!response.ok) return null;
      const email = ((await response.json()) as { email: string | null }).email;
      env.kept.setItem(KEPT, JSON.stringify({ ...kept(), email }));
      return email;
    },
    events(route, onMessage) {
      const stop = new AbortController();
      const wait = () =>
        new Promise<void>((resolve) => {
          const timer = setTimeout(resolve, RECONNECT_MS);
          stop.signal.addEventListener("abort", () => (clearTimeout(timer), resolve()), { once: true });
        });
      void (async () => {
        while (!stop.signal.aborted) {
          try {
            const response = await request(route, { headers: { accept: "text/event-stream" }, signal: stop.signal });
            if (response.ok && response.body) await eachEvent(response.body, onMessage);
          } catch (failed) {
            if (failed instanceof SignInEnded) return;
          }
          await wait();
        }
      })();
      return () => stop.abort();
    },
    onEnded(listener) {
      if (ended) listener();
      else listeners.push(listener);
    },
    carried: () => read<Carried>(env.passing, CARRIED),
    settle: () => env.passing.removeItem(CARRIED),
    brought: () => read<string[]>(env.kept, BROUGHT) ?? [],
    bring(sources) {
      env.kept.setItem(BROUGHT, JSON.stringify([...new Set([...this.brought(), ...sources])]));
    },
    async signOut() {
      const now = read<Kept>(env.kept, KEPT);
      env.kept.removeItem(KEPT);
      env.kept.removeItem(KEPT_WITH_IT);
      const token = now?.refresh ?? now?.access;
      // The server forgets the sign-in too (RFC 7009); a page that cannot reach it is signed out here all the same.
      if (now?.revocation && token) {
        await env.fetch(now.revocation, form({ token, client_id: now.client })).catch(() => {});
      }
      env.go(env.home);
    },
  };
}

/** Three of the comments a server sends every 15 s to keep a stream open. */
const SILENT_MS = 45_000;

/**
 * Call `onMessage` with the data of each server-sent event until the stream ends.
 *
 * A stream that goes silent for `silentMs` is given up as a TypeError, as a
 * dropped connection is: a phone that slept holds one that never ends and
 * never speaks again.
 */
export async function eachEvent(body: ReadableStream<Uint8Array>, onMessage: (data: string) => void, silentMs = SILENT_MS): Promise<void> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  const next = () => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const silent = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new TypeError("the stream went silent")), silentMs);
    });
    return Promise.race([reader.read(), silent]).finally(() => clearTimeout(timer));
  };
  let unread = "";
  for (;;) {
    const { done, value } = await next().catch((failed) => {
      void reader.cancel().catch(() => {});
      throw failed;
    });
    if (done) return;
    const events = (unread + decoder.decode(value, { stream: true })).split(/\r?\n\r?\n/);
    unread = events.pop()!;
    for (const event of events) {
      const data = event
        .split(/\r?\n/)
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).replace(/^ /, ""));
      if (data.length > 0) onMessage(data.join("\n"));
    }
  }
}

/** Leave for `server`'s sign-in page; the page it returns to is signed in, and has `carrying` to show. */
export async function signIn(server: string, env: Browser, carrying?: Carried): Promise<void> {
  const host = new URL(server).host;
  let metadata: Metadata;
  try {
    const response = await env.fetch(`${server}/.well-known/oauth-authorization-server`);
    if (!response.ok) throw new Error(`status ${response.status}`);
    metadata = (await response.json()) as Metadata;
  } catch (failed) {
    throw new Error(`${host} did not say how to sign in (${(failed as Error).message}): try again in a moment`);
  }
  const client = await clientFor(server, metadata, env);
  const verifier = random();
  const state = random();
  const challenge = base64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
  const pending: Pending = {
    issuer: metadata.issuer,
    token: metadata.token_endpoint,
    revocation: metadata.revocation_endpoint,
    server,
    client,
    state,
    verifier,
  };
  env.passing.setItem(PENDING, JSON.stringify(pending));
  if (carrying) env.passing.setItem(CARRIED, JSON.stringify(carrying));
  else env.passing.removeItem(CARRIED);
  const query = new URLSearchParams({
    response_type: "code",
    client_id: client,
    redirect_uri: env.home,
    state,
    code_challenge: challenge,
    code_challenge_method: "S256",
    scope: "mcp offline_access",
    resource: resource(server),
  });
  env.go(`${metadata.authorization_endpoint}?${query}`);
}

/** The name the page signs in under: its metadata document where the server reads one, a registration where it does not. */
async function clientFor(server: string, metadata: Metadata, env: Browser): Promise<string> {
  const document = new URL("oauth-client.json", env.home).href;
  if (metadata.client_id_metadata_document_supported && document.startsWith("https://")) return document;

  const registered = read<Registered>(env.kept, CLIENT);
  if (registered?.server === server && registered.redirect === env.home && (registered.expires === null || registered.expires > env.now())) {
    return registered.client;
  }
  const host = new URL(server).host;
  if (!metadata.registration_endpoint) throw new Error(`${host} takes neither this page's client document nor a registration, so the page cannot sign in there`);
  const response = await env.fetch(metadata.registration_endpoint, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      client_name: "ParCAD web",
      redirect_uris: [env.home],
      token_endpoint_auth_method: "none",
      grant_types: ["authorization_code", "refresh_token"],
      response_types: ["code"],
    }),
  });
  if (!response.ok) throw new Error(`${host} would not register this page (${await refusal(response)})`);
  const made = (await response.json()) as { client_id: string; client_secret_expires_at?: number };
  const now: Registered = {
    server,
    redirect: env.home,
    client: made.client_id,
    expires: made.client_secret_expires_at ? made.client_secret_expires_at * 1000 : null,
  };
  env.kept.setItem(CLIENT, JSON.stringify(now));
  return made.client_id;
}
