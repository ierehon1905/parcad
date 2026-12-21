import { describe, expect, test } from "bun:test";

import { eachEvent, signIn, signedIn, SignInEnded, type Browser } from "./account";

const SERVER = "https://hosted.example.test";
const HOME = "https://page.example.test/app/";

class Memory {
  private items = new Map<string, string>();
  getItem = (key: string) => this.items.get(key) ?? null;
  setItem = (key: string, value: string) => void this.items.set(key, value);
  removeItem = (key: string) => void this.items.delete(key);
}

/** The edge as far as a page calls it: metadata, registration, tokens that rotate, and one window route. */
function hosted(options: { documents?: boolean } = {}) {
  const server = {
    registrations: 0,
    refreshes: 0,
    revoked: [] as string[],
    /** Tokens the window route answers; everything else is a 401. */
    good: new Set<string>(),
    /** Refresh tokens the token endpoint still takes. */
    refreshable: new Set<string>(),
    lifetime: 3600,
    /** The address the server tells a page it signed in; null when the sign-in carries none. */
    email: "visitor@example.test" as string | null,
    down: false,
    issued: 0,
    asked: [] as { url: string; fields: Record<string, string> }[],
    issue() {
      const n = ++server.issued;
      server.good.add(`access-${n}`);
      server.refreshable.add(`refresh-${n}`);
      return Response.json({ access_token: `access-${n}`, refresh_token: `refresh-${n}`, expires_in: server.lifetime });
    },
    fetch: async (input: string, init: RequestInit = {}) => {
      const url = new URL(input);
      const fields = Object.fromEntries(new URLSearchParams(typeof init.body === "string" ? init.body : ""));
      server.asked.push({ url: url.href, fields });
      if (url.pathname === "/.well-known/oauth-authorization-server") {
        return Response.json({
          issuer: SERVER,
          authorization_endpoint: `${SERVER}/authorize`,
          token_endpoint: `${SERVER}/oauth/token`,
          revocation_endpoint: `${SERVER}/oauth/token`,
          registration_endpoint: `${SERVER}/oauth/register`,
          client_id_metadata_document_supported: options.documents ?? false,
        });
      }
      if (url.pathname === "/oauth/register") {
        server.registrations += 1;
        return Response.json({ client_id: `registered-${server.registrations}`, client_secret_expires_at: 0 }, { status: 201 });
      }
      if (url.pathname === "/oauth/token") {
        if (server.down) return new Response("down", { status: 503 });
        if (fields.token) {
          server.revoked.push(fields.token);
          return new Response(null, { status: 200 });
        }
        if (fields.grant_type === "authorization_code") {
          return fields.code === "good-code" ? server.issue() : Response.json({ error: "invalid_grant", error_description: "the code is spent" }, { status: 400 });
        }
        server.refreshes += 1;
        if (!server.refreshable.delete(fields.refresh_token)) return Response.json({ error: "invalid_grant" }, { status: 400 });
        return server.issue();
      }
      if (url.pathname === "/mcp/account") {
        const bearer = new Headers(init.headers).get("authorization")?.slice("Bearer ".length) ?? "";
        return server.good.has(bearer) ? Response.json({ account: "u-test", email: server.email }) : new Response(null, { status: 401 });
      }
      if (url.pathname === "/mcp/api/projects") {
        const bearer = new Headers(init.headers).get("authorization")?.slice("Bearer ".length) ?? "";
        return server.good.has(bearer) ? Response.json({ projects: ["bracket"], as: bearer }) : new Response(null, { status: 401 });
      }
      return new Response("not found", { status: 404 });
    },
  };
  return server;
}

function page(fetch: Browser["fetch"], home = HOME) {
  const page = {
    kept: new Memory(),
    passing: new Memory(),
    address: home,
    went: [] as string[],
    clock: 1_000_000,
    env: undefined as unknown as Browser,
  };
  page.env = {
    fetch,
    kept: page.kept,
    passing: page.passing,
    home,
    here: () => new URL(page.address),
    go: (url) => void page.went.push(url),
    settle: (url) => void (page.address = url),
    alone: (_name, work) => work(),
    now: () => page.clock,
  };
  return page;
}

/** Sign in as far as the server's page, then come back with `query` as that page would send it. */
async function comeBack(tab: ReturnType<typeof page>, query: (asked: URLSearchParams) => Record<string, string>) {
  await signIn(SERVER, tab.env);
  const asked = new URL(tab.went.at(-1)!).searchParams;
  tab.address = `${HOME}?${new URLSearchParams(query(asked))}`;
  return asked;
}

const returned = (asked: URLSearchParams) => ({ code: "good-code", state: asked.get("state")!, iss: SERVER });

describe("signing in", () => {
  test("a page nobody signed in is signed out, and stays out of the server's way", () => {
    const server = hosted();
    expect(signedIn(SERVER, page(server.fetch).env)).toBeNull();
    expect(server.asked).toEqual([]);
  });

  test("asks for the resource with PKCE under a client it registered once", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await signIn(SERVER, tab.env);
    await signIn(SERVER, tab.env);
    expect(server.registrations).toBe(1);
    const asked = new URL(tab.went[1]);
    expect(asked.origin + asked.pathname).toBe(`${SERVER}/authorize`);
    expect(Object.fromEntries(asked.searchParams)).toMatchObject({
      response_type: "code",
      client_id: "registered-1",
      redirect_uri: HOME,
      code_challenge_method: "S256",
      scope: "mcp offline_access",
      resource: `${SERVER}/mcp`,
    });
    expect(asked.searchParams.get("code_challenge")).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(asked.searchParams.get("state")).not.toBe(new URL(tab.went[0]).searchParams.get("state"));
  });

  test("names itself by its metadata document where the server reads one, and registers nothing", async () => {
    const server = hosted({ documents: true });
    const tab = page(server.fetch);
    await signIn(SERVER, tab.env);
    expect(new URL(tab.went[0]).searchParams.get("client_id")).toBe(`${HOME}oauth-client.json`);
    expect(server.registrations).toBe(0);
  });

  test("a page on plain http registers even where documents are read: a document has to be https", async () => {
    const server = hosted({ documents: true });
    const tab = page(server.fetch, "http://127.0.0.1:1420/");
    await signIn(SERVER, tab.env);
    expect(new URL(tab.went[0]).searchParams.get("client_id")).toBe("registered-1");
  });

  test("the page it returns to is signed in: the code becomes a token before the first request, and leaves the address bar", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await comeBack(tab, returned);
    const account = signedIn(SERVER, tab.env)!;
    expect(tab.address).toBe(HOME);
    expect(account.host).toBe("hosted.example.test");
    const listed = await account.request("projects", { method: "GET" });
    expect(await listed.json()).toEqual({ projects: ["bracket"], as: "access-1" });
    const exchange = server.asked.find((ask) => ask.fields.grant_type === "authorization_code")!;
    expect(exchange.fields).toMatchObject({ code: "good-code", redirect_uri: HOME, client_id: "registered-1", resource: `${SERVER}/mcp` });
    expect(exchange.fields.code_verifier).toMatch(/^[A-Za-z0-9_-]{43}$/);

    // The next load finds the token and spends nothing.
    const before = server.asked.length;
    expect(signedIn(SERVER, tab.env)).not.toBeNull();
    expect(server.asked.length).toBe(before);
  });

  test("a return for another sign-in, a declined one, and one from another issuer all leave the page signed out", async () => {
    for (const query of [
      (asked: URLSearchParams) => ({ code: "good-code", state: `${asked.get("state")}x` }),
      (asked: URLSearchParams) => ({ error: "access_denied", state: asked.get("state")! }),
      (asked: URLSearchParams) => ({ ...returned(asked), iss: "https://elsewhere.example.test" }),
    ]) {
      const server = hosted();
      const tab = page(server.fetch);
      await comeBack(tab, query);
      expect(signedIn(SERVER, tab.env)).toBeNull();
      expect(server.asked.some((ask) => ask.fields.grant_type === "authorization_code")).toBe(false);
    }
  });

  test("a code the server will not take ends the sign-in, in the server's words, for every request", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await comeBack(tab, (asked) => ({ ...returned(asked), code: "spent" }));
    const account = signedIn(SERVER, tab.env)!;
    let ended = 0;
    account.onEnded(() => (ended += 1));
    const failed = await account.request("projects", { method: "GET" }).catch((error: Error) => error);
    expect(failed).toBeInstanceOf(SignInEnded);
    expect((failed as Error).message).toBe("the sign-in to hosted.example.test did not finish (the code is spent): sign in again");
    expect(await account.request("projects", { method: "GET" }).catch((error: Error) => error.message)).toBe((failed as Error).message);
    expect(ended).toBe(1);
  });
});

describe("a signed-in page", () => {
  async function signedInPage(server = hosted()) {
    const tab = page(server.fetch);
    await comeBack(tab, returned);
    const account = signedIn(SERVER, tab.env)!;
    await account.request("projects", { method: "GET" });
    return { server, tab, account };
  }

  test("renews a token about to run out before sending it, and one the server refuses after", async () => {
    const { server, tab, account } = await signedInPage();
    tab.clock += (server.lifetime - 30) * 1000;
    expect(await (await account.request("projects", { method: "GET" })).json()).toMatchObject({ as: "access-2" });
    expect(server.refreshes).toBe(1);

    server.good.delete("access-2");
    expect(await (await account.request("projects", { method: "GET" })).json()).toMatchObject({ as: "access-3" });
    expect(server.refreshes).toBe(2);
  });

  test("takes the token another tab renewed rather than renewing again", async () => {
    const { server, tab, account } = await signedInPage();
    const other = signedIn(SERVER, tab.env)!;
    server.good.delete("access-1");
    await other.request("projects", { method: "GET" });
    await account.request("projects", { method: "GET" });
    expect(server.refreshes).toBe(1);
  });

  test("a refused renewal ends the sign-in and says to sign in again; a server that is down ends nothing", async () => {
    const { server, account } = await signedInPage();
    let ended = 0;
    account.onEnded(() => (ended += 1));
    server.good.clear();
    server.down = true;
    expect(await account.request("projects", { method: "GET" }).catch((error: Error) => error.message)).toBe("hosted.example.test is not answering (503)");
    expect(ended).toBe(0);

    server.down = false;
    server.refreshable.clear();
    const failed = await account.request("projects", { method: "GET" }).catch((error: Error) => error);
    expect(failed).toBeInstanceOf(SignInEnded);
    expect((failed as Error).message).toBe("the sign-in to hosted.example.test has ended (invalid_grant): sign in again");
    expect(ended).toBe(1);
    account.onEnded(() => (ended += 1));
    expect(ended).toBe(2);
  });

  test("is told once who signed in, and keeps knowing through a renewed token and a reload", async () => {
    const { server, tab, account } = await signedInPage();
    const asked = () => server.asked.filter((ask) => ask.url.endsWith("/mcp/account")).length;
    expect(await account.who()).toBe("visitor@example.test");
    tab.clock += (server.lifetime - 30) * 1000;
    await account.request("projects", { method: "GET" });
    expect(await account.who()).toBe("visitor@example.test");
    expect(await signedIn(SERVER, tab.env)!.who()).toBe("visitor@example.test");
    expect(asked()).toBe(1);
  });

  test("still knows who signed in with no network and a token that has run out", async () => {
    const { server, tab, account } = await signedInPage();
    expect(await account.who()).toBe("visitor@example.test");
    tab.clock += server.lifetime * 1000;
    tab.env.fetch = () => Promise.reject(new TypeError("Load failed"));
    expect(await signedIn(SERVER, tab.env)!.who()).toBe("visitor@example.test");
  });

  test("a sign-in that carries no address has none, and a server that cannot say is asked again", async () => {
    const none = hosted();
    none.email = null;
    const { account } = await signedInPage(none);
    expect(await account.who()).toBeNull();
    expect(await account.who()).toBeNull();
    expect(none.asked.filter((ask) => ask.url.endsWith("/mcp/account")).length).toBe(1);

    const old = hosted();
    const page = await signedInPage(old);
    const real = old.fetch;
    old.fetch = async (url, init) => (new URL(url).pathname === "/mcp/account" ? new Response("not found", { status: 404 }) : real(url, init));
    page.tab.env.fetch = (url, init) => old.fetch(url, init);
    expect(await signedIn(SERVER, page.tab.env)!.who()).toBeNull();
    old.fetch = real;
    expect(await signedIn(SERVER, page.tab.env)!.who()).toBe("visitor@example.test");
  });

  test("signing out revokes the sign-in on the server, forgets it here, and loads the page again", async () => {
    const { server, tab, account } = await signedInPage();
    await account.signOut();
    expect(server.revoked).toEqual(["refresh-1"]);
    expect(tab.went.at(-1)).toBe(HOME);
    expect(signedIn(SERVER, tab.env)).toBeNull();
  });

  test("is signed out of a server the page was not built for", async () => {
    const { tab } = await signedInPage();
    expect(signedIn("https://another.example.test", tab.env)).toBeNull();
  });
});

describe("a part taken through the sign-in", () => {
  const part = { as: "copy" as const, open: { name: "stands/phone stand", script: "return box(1, 2, 3);" } };

  test("is there for the page that returns, until the page says it has it", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await signIn(SERVER, tab.env, part);
    tab.address = `${HOME}?${new URLSearchParams(returned(new URL(tab.went.at(-1)!).searchParams))}`;
    const account = signedIn(SERVER, tab.env)!;
    expect(account.carried()).toEqual(part);
    await account.request("projects", { method: "GET" });
    // A reload before the page has it finds it again.
    expect(signedIn(SERVER, tab.env)!.carried()).toEqual(part);
    account.settle();
    expect(signedIn(SERVER, tab.env)!.carried()).toBeNull();
  });

  test("takes along what was typed for the assistant, for the page that returns to build", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await signIn(SERVER, tab.env, { ...part, ask: "a hook for a 20 mm broom handle" });
    tab.address = `${HOME}?${new URLSearchParams(returned(new URL(tab.went.at(-1)!).searchParams))}`;
    expect(signedIn(SERVER, tab.env)!.carried()?.ask).toBe("a hook for a 20 mm broom handle");
  });

  test("is dropped when nobody signed in, and when the next sign-in carries none", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await signIn(SERVER, tab.env, part);
    const asked = new URL(tab.went.at(-1)!).searchParams;
    tab.address = `${HOME}?${new URLSearchParams({ error: "access_denied", state: asked.get("state")! })}`;
    expect(signedIn(SERVER, tab.env)).toBeNull();

    await comeBack(tab, returned);
    expect(signedIn(SERVER, tab.env)!.carried()).toBeNull();

    await signIn(SERVER, tab.env, part);
    await comeBack(tab, returned);
    expect(signedIn(SERVER, tab.env)!.carried()).toBeNull();
  });
});

describe("what was brought", () => {
  test("is remembered in the browser, each digest once, across sign-ins", async () => {
    const server = hosted();
    const tab = page(server.fetch);
    await comeBack(tab, returned);
    const account = signedIn(SERVER, tab.env)!;
    await account.request("projects", { method: "GET" });
    expect(account.brought()).toEqual([]);
    account.bring(["a", "b"]);
    account.bring(["b", "c"]);
    await account.signOut();
    await comeBack(tab, returned);
    expect(signedIn(SERVER, tab.env)!.brought()).toEqual(["a", "b", "c"]);
  });
});

describe("eachEvent", () => {
  const stream = (...chunks: string[]) =>
    new ReadableStream<Uint8Array>({
      start(controller) {
        for (const chunk of chunks) controller.enqueue(new TextEncoder().encode(chunk));
        controller.close();
      },
    });

  test("gives the data of each event, across chunk boundaries, and skips comments", async () => {
    const seen: string[] = [];
    await eachEvent(stream(": keep-alive\n\ndata: {\"revi", "sion\":1}\n\ndata: one\ndata: two\r\n\r\nevent: named\n\ndata: unfinished"), (data) => seen.push(data));
    expect(seen).toEqual(['{"revision":1}', "one\ntwo"]);
  });

  test("gives up a stream that has gone silent, as a dropped connection, and lets go of it", async () => {
    let released = false;
    const silent = new ReadableStream<Uint8Array>({
      start: (controller) => controller.enqueue(new TextEncoder().encode("data: one\n\n")),
      cancel: () => void (released = true),
    });
    const seen: string[] = [];
    await expect(eachEvent(silent, (data) => seen.push(data), 20)).rejects.toBeInstanceOf(TypeError);
    expect(seen).toEqual(["one"]);
    expect(released).toBe(true);
  });
});
