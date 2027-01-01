/**
 * The OAuth front of the hosted parcad, at the public host. It is the
 * authorization server (discovery, registration, tokens, the sign-in pages)
 * and the edge in front of `/mcp`: a request with one of its tokens goes on to
 * the host with a pass naming the account; a request with the host's own
 * static token goes on untouched, for the host to check; one with no token
 * goes on as a visitor, whose listing the host answers, and from Claude the
 * making of a first part.
 * Under `/mcp/api/` the same tokens open the routes behind the window, for
 * ParCAD web signed in, and under `/mcp/api/assistant` the built-in
 * assistant's service, when the server has one. On parcad.dev it answers
 * `/counted`, where the site's pages post their daily totals, and `/p/`, where
 * parts shared by link are open to anyone; the check of those parts leaves its
 * messages for the developer at `/p/checked`. While the host cannot be reached,
 * its spare answers for it (reach.ts); `/far/` is where the host has a build
 * done on the spare.
 * parcad-infra's ACCOUNTS.md has the design; edge/README.md how to run it.
 */

import { OAuthProvider } from "@cloudflare/workers-oauth-provider";
import { WorkerEntrypoint } from "cloudflare:workers";

import { fingerprint } from "./access";
import { checked, CHECKED_PATH } from "./checked";
import { connected } from "./connected";
import { COUNT_PATH } from "./counted";
import type { Env } from "./env";
import { carrying, type Telling, toDeveloper } from "./feedback";
import { asAccount, assistantRoute, asVisitor, isStaticToken, toAssistant, untouched, windowRoute } from "./forward";
import { countPage } from "./page-counts";
import { toSpare } from "./reach";
import { isShared, sharedPart } from "./reports";
import { MID_CHAT, pages } from "./signin";

/** Long, because claude.ai often fails to refresh (anthropics/claude-ai-mcp #228); a grant is revoked by deleting it. */
const ACCESS_TOKEN_S = 7 * 86_400;
/** Counted from the last renewal, so an app in use stays signed in: counted from the sign-in, it cut people off mid-use. */
const REFRESH_TOKEN_S = 30 * 86_400;

/**
 * What a grant carries: the account, the code's fingerprint when the access
 * code signed it in, and the address for a client that shows its user who is
 * signed in (`BROWSER_CLIENTS`). No other client is given the address.
 * `waiting` is the page that opens a chat once the client has its token, and is gone from the grant by then.
 */
interface Props {
  account: string;
  access?: string;
  email?: string;
  waiting?: string;
}

/** Who a token signs in, for the page that holds it: ParCAD web shows this beside its account entry. */
const WHO = "/mcp/account";

let built: { host: string; provider: OAuthProvider<Env> } | undefined;

/** A signed-in request, or a challenge to sign in again when its access code has been changed or deleted since. */
async function signedIn(request: Request, env: Env, props: Props): Promise<Response> {
  if (props.access !== undefined && props.access !== (await fingerprint(env))) {
    const challenge = `Bearer realm="OAuth", resource_metadata="${env.PUBLIC_HOST}/.well-known/oauth-protected-resource/mcp", error="invalid_token"`;
    return new Response(null, { status: 401, headers: { "www-authenticate": challenge, "cache-control": "no-store" } });
  }
  const path = new URL(request.url).pathname;
  if (path === WHO && request.method === "GET") {
    return Response.json({ account: props.account, email: props.email ?? null }, { headers: { "cache-control": "no-store" } });
  }
  const assistant = assistantRoute(path);
  if (assistant) return toAssistant(request, env, props.account, assistant);
  const route = windowRoute(path);
  if (route) return asAccount(request, env, props.account, route);
  return carrying(request, env, (request) => asAccount(request, env, props.account));
}

/** Built on the first request: the resource it protects is named after PUBLIC_HOST. */
function provider(env: Env): OAuthProvider<Env> {
  if (built?.host !== env.PUBLIC_HOST) {
    const provider = new OAuthProvider<Env>({
      apiRoute: "/mcp",
      apiHandler: {
        fetch: (request, env, ctx) => signedIn(request, env, (ctx as ExecutionContext & { props: Props }).props),
      },
      defaultHandler: { fetch: (request, env) => pages(request, env) },
      authorizeEndpoint: "/authorize",
      tokenEndpoint: "/oauth/token",
      clientRegistrationEndpoint: "/oauth/register",
      scopesSupported: ["mcp", "offline_access"],
      resourceMetadata: { resource: `${env.PUBLIC_HOST}/mcp`, authorization_servers: [env.PUBLIC_HOST] },
      requiredScopes: ["mcp"],
      clientIdMetadataDocumentEnabled: true,
      accessTokenTTL: ACCESS_TOKEN_S,
      refreshTokenTTL: REFRESH_TOKEN_S,
      refreshTokenIdleTTL: REFRESH_TOKEN_S,
      tokenExchangeCallback: async ({ props, env }) => {
        const { waiting, ...kept } = props as Props;
        if (waiting === undefined) return;
        await connected(env, waiting);
        return { newProps: kept };
      },
    });
    built = { host: env.PUBLIC_HOST, provider };
  }
  return built.provider;
}

/** A token the library refuses, with the fix in the challenge: Codex shows the header and drops the body. */
function explained(response: Response): Response {
  const challenge = response.headers.get("www-authenticate") ?? "";
  if (response.status !== 401 || !challenge.includes('error="invalid_token"') || challenge.includes("error_description")) {
    return response;
  }
  const headers = new Headers(response.headers);
  headers.set(
    "www-authenticate",
    `${challenge}, error_description="this server did not issue that token, or it has expired or been revoked: sign in again from your MCP client"`,
  );
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

/** A guest's refusal, whose sign-in is asked for under a scope that says it starts in the middle of a chat: Claude asks for the scopes a challenge names. */
function midChat(response: Response): Response {
  const challenge = response.headers.get("www-authenticate");
  if (response.status !== 401 || !challenge) return response;
  const headers = new Headers(response.headers);
  headers.set("www-authenticate", challenge.replace('scope="mcp"', `scope="mcp ${MID_CHAT}"`));
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

/** What a request with no bearer may be: a listing, a session's stream, the session's end. The host decides which it answers. */
const VISITING = new Set(["GET", "POST", "DELETE"]);

/**
 * Whether a request comes from where Claude calls connectors, as Anthropic publishes it
 * (platform.claude.com/docs/en/api/ip-addresses): 160.79.104.0/21 and 153.61.216.0/21.
 * It says the call came through Claude, never whose it is.
 */
export function fromClaude(request: Request): boolean {
  const [a, b, c] = (request.headers.get("cf-connecting-ip") ?? "").split(".").map(Number);
  return (a === 160 && b === 79 && c >= 104 && c <= 111) || (a === 153 && b === 61 && c >= 216 && c <= 223);
}

/** The developer's chat for the operator's other Workers: a named entrypoint answers a service binding and no request from outside. */
export class Developer extends WorkerEntrypoint<Env> {
  tell(text: string, how?: Telling): Promise<boolean> {
    return toDeveloper(this.env, text, how);
  }
}

export default {
  async fetch(request, env, ctx) {
    const path = new URL(request.url).pathname;
    if (path === COUNT_PATH) return countPage(request, env);
    if (path === CHECKED_PATH) return checked(request, env);
    if (isShared(path)) return sharedPart(request, env);
    if (path.startsWith("/far/")) return toSpare(request, env);
    if (path !== "/mcp") return provider(env).fetch(request, env, ctx);
    if (isStaticToken(request)) return carrying(request, env, (request) => untouched(request, env));
    const guest = env.GUESTS === "1" && fromClaude(request);
    if ((guest || env.LIST_WITHOUT_SIGN_IN === "1") && !request.headers.has("authorization") && VISITING.has(request.method)) {
      // The host lists its tools to anyone. What it refuses gets the library's
      // challenge instead of the host's, since that one names the metadata a
      // client signs in from.
      const visit = await asVisitor(request.clone(), env, guest);
      if (visit.status !== 401) return visit;
      if (guest) return midChat(await provider(env).fetch(request, env, ctx));
    }
    return explained(await provider(env).fetch(request, env, ctx));
  },
} satisfies ExportedHandler<Env>;
