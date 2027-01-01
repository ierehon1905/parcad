import type { OAuthHelpers } from "@cloudflare/workers-oauth-provider";

export interface Env {
  /** Where clients reach the edge: `https://mcp.parcad.dev`. */
  PUBLIC_HOST: string;
  /** Where the edge reaches the host: `https://origin.parcad.dev`. */
  ORIGIN: string;
  /** The Worker that stands in for the host while it cannot be reached (`spare/`); unset, a host that is gone is an error. */
  SPARE?: Fetcher;
  /** Where the test's spare runs in place of SPARE; read on a loopback PUBLIC_HOST only. */
  TEST_SPARE?: string;
  MAIL_FROM: string;
  /** The Ed25519 private key the passes are signed with, PKCS#8 base64. A secret. */
  EDGE_KEY: string;
  /**
   * Where the edge reaches the built-in assistant's service, such as `https://assistant-origin.parcad.dev`;
   * unset, this server has no assistant and `/mcp/api/assistant` says so.
   */
  ASSISTANT?: string;
  /** "1" when the assistant's service has a second provider for the countries Anthropic does not serve: `/privacy` names it only then. */
  ASSISTANT_ELSEWHERE?: string;
  /** The country every request is taken to come from, as `RU` or `UA-43`; read on a loopback PUBLIC_HOST only. */
  TEST_COUNTRY?: string;
  /** "1" forwards a tokenless `/mcp` request to the host as a visitor; unset, the edge answers 401 itself. */
  LIST_WITHOUT_SIGN_IN?: string;
  /** "1" lets a person in Claude make a first part before signing in: only calls from Anthropic's own addresses. */
  GUESTS?: string;
  /**
   * Comma-separated client ids whose tokens each browser keeps for itself: ParCAD web's
   * metadata document. A sign-in through one leaves the same account's other sign-ins standing.
   */
  BROWSER_CLIENTS?: string;
  /** "1" lets in only listed addresses; unset, every verified address signs in. */
  INVITE_ONLY?: string;
  /** With INVITE_ONLY: comma-separated addresses let in besides `allow:<email>` in ACCOUNTS. */
  ALLOW_EMAILS?: string;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_CLIENT_SECRET?: string;
  GITHUB_CLIENT_ID?: string;
  GITHUB_CLIENT_SECRET?: string;
  /** "Sign in with ChatGPT": a client id OpenAI issues, `oaiapp_…`, and its secret. */
  CHATGPT_CLIENT_ID?: string;
  CHATGPT_CLIENT_SECRET?: string;
  /** Where the test's mock of OpenAI's sign-in runs; read on a loopback PUBLIC_HOST only. */
  TEST_CHATGPT_ISSUER?: string;
  /** Sends the email codes: Cloudflare Email Sending. */
  EMAIL?: SendEmail;
  /** Sends a code when EMAIL would not. With neither, a local run prints them. */
  RESEND_API_KEY?: string;
  /** A bot and the developer's chat with it, where a `send_feedback` message is delivered. Secrets. */
  TELEGRAM_BOT_TOKEN?: string;
  TELEGRAM_CHAT_ID?: string;
  /** Where the test's mock of Telegram's Bot API runs; read on a loopback PUBLIC_HOST only. */
  TEST_TELEGRAM_API?: string;
  /** The access code a directory's reviewer signs in with, each sign-in as an account of its own; unset, the way in does not exist. A secret. */
  REVIEW_CODE?: string;
  /** The key `parcad shared check` sends its messages to `/p/checked` with; unset, that path is a 404. A secret. */
  SHARED_CHECK_KEY?: string;
  /** The token OpenAI's plugin portal asks to find at `/.well-known/openai-apps-challenge`; unset, that path is a 404. A secret. */
  OPENAI_APPS_CHALLENGE?: string;
  /** "1" offers a sign-in that takes any address, on a loopback PUBLIC_HOST only. */
  TEST_SIGN_IN?: string;
  OAUTH_KV: KVNamespace;
  ACCOUNTS: KVNamespace;
  /** The daily totals of parcad.dev's pages (`page-counts.ts`); unset, a page's report is answered and kept nowhere. */
  COUNTS?: D1Database;
  OAUTH_PROVIDER: OAuthHelpers;
}

/** Whether the edge runs on this machine, where test switches are honoured. */
export function loopbackHost(env: Env): boolean {
  return /^http:\/\/(127\.0\.0\.1|localhost)(:\d+)?$/.test(env.PUBLIC_HOST);
}

/** The test sign-in, which trusts any address typed, never runs on a public host. */
export function testSignIn(env: Env): boolean {
  return env.TEST_SIGN_IN === "1" && loopbackHost(env);
}

/** Whether `client` keeps a token in every browser it signs in from, so that one sign-in must not end another. */
export function perBrowser(env: Env, client: string): boolean {
  return (env.BROWSER_CLIENTS ?? "").split(",").some((listed) => listed.trim() === client);
}
