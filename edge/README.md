# The edge: sign-in for a hosted ParCAD

A Cloudflare Worker at the public host (`mcp.parcad.dev`) that signs people in
and forwards their requests to `parcad serve --hosted` behind it.

- **Authorization server.** It runs `@cloudflare/workers-oauth-provider` (MIT),
  which provides discovery, client registration (DCR, and CIMD under
  `--env production`), PKCE, tokens and refresh. Access tokens last 7 days,
  refresh tokens 30 from the last renewal, so an app in use stays signed in.
- **Sign-in.** One page offers Google, GitHub, ChatGPT, or a six-digit code
  sent by email. Each ends in a verified address, and sign-up is open: every
  verified address gets an account. The host's per-account limits are what
  hold the box.
  - ChatGPT is OpenAI's "Sign in with ChatGPT": OIDC with PKCE, an RS256 ID
    token checked against OpenAI's published keys, and the address taken only
    when `email_verified` is true. Only that token is read, and nothing of
    OpenAI's is kept.
  - There is no Claude button. Anthropic does not permit a third party to
    offer Claude.ai login
    ([Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance),
    "Authentication and credential use").
- **Its language.** The sign-in, the email with the code and the first requests
  are in the first language of the browser's list there are words in
  (`src/words.ts`, `src/languages/`); nothing is kept of the list. A language
  added to the chat's page (`app/src/viewer/languages/`) is added here too: the
  first requests are read from its file. The notice, the terms, the reviewer's form,
  a refusal by Google, GitHub or ChatGPT and what only an operator or a client's
  author meets are in English.
- **After the first sign-in.** A new account is offered three first requests on
  the way back to its app (`welcome` in `src/pages.ts`); a returning one goes
  straight back. Going back is what finishes the connection, so the chat opens
  in a second tab.
  - ChatGPT opens a chat with the request typed in.
  - Claude heads a request from a link with a red warning, so there it is
    copied. `/chat` opens beside it and waits for Claude to fetch its tokens
    before it goes to a new chat (`src/connected.ts`): a chat opened earlier
    has no ParCAD in it.
  - That is for claude.ai in a browser, which `Sec-Fetch-Site` tells from
    Claude's apps. A person from an app copies the request and goes back.
  - A guest who signs in from the middle of a chat goes straight back to it:
    their refusal names the scope `mid-chat`, and Claude asks for the scopes a
    refusal names.
- **The invite switch.** `INVITE_ONLY=1` turns sign-up into a list, for a box
  under load or abuse. An address is then listed in `ALLOW_EMAILS` or as
  `allow:<address>` in the `ACCOUNTS` namespace, and any other address gets
  the "not on the list" page.
- **The reviewer's access code.** A directory's reviewer rarely has a Google
  or GitHub account that gets past a new-device check, so the secret
  `REVIEW_CODE` adds one more way in: a quiet "Have an access code?" link
  under the others, leading to a form for the code. The right code, compared
  in constant time, signs in as an account opened for that sign-in alone,
  `review-` and ten hex digits, which sees the shipped parts like any new
  account, so two reviewers never edit one another's parts. A wrong one says only that it is wrong,
  and ten in an hour refuse even the right one until the hour is up. Set it
  with `bun x wrangler secret put REVIEW_CODE --env production`, and rotate it
  the same way: a sign-in keeps the code's SHA-256 and `/mcp` checks it on
  every request, so a new code shuts out every token the old one signed in.
  `bun x wrangler secret delete REVIEW_CODE --env production` removes the
  link, the route and those tokens together. Nothing about the reviewer is
  kept.
- **OpenAI's domain check.** A ChatGPT app is listed only once its portal
  finds the token it issued at `/.well-known/openai-apps-challenge`, as plain
  text and nothing else. The secret `OPENAI_APPS_CHALLENGE` is that token
  (`bun x wrangler secret put OPENAI_APPS_CHALLENGE --env production`);
  unset, the path is a 404.
- **Where to report a vulnerability.** `/.well-known/security.txt`
  ([RFC 9116](https://www.rfc-editor.org/info/rfc9116)) is a static file, written
  into `public/` by the `[build]` of `wrangler.toml` before each deploy and each
  `wrangler dev`. `tools/security-txt.ts` is the one text for this host and
  parcad.dev. It expires 300 days after the deploy, and
  `.github/workflows/security-txt.yml` fails once a week from 60 days before that.
- **A page signs in from every browser.** A sign-in normally ends the
  account's earlier ones through the same client, which suits an app that
  keeps one token. ParCAD web keeps a token in each browser, so the client
  ids listed in `BROWSER_CLIENTS` (its metadata document's address) are
  exempt: signing in on a phone leaves the laptop signed in.
- **A page is told who is signed in.** `GET /mcp/account` answers the token's
  account id, and the address for a sign-in through a `BROWSER_CLIENTS`
  client, which ParCAD web shows beside its account entry. An AI client's
  sign-in carries no address and is told none.
- **Shutting someone out.** The host's `--revoked` (`PARCAD_REVOKED` in the
  container) does it. Signing in again gives the same account id, so a
  revoked account stays shut.
- **Accounts.** An address maps to an account id the first time it signs in
  (`email:<address>` → `u-…`). To keep an existing account, write that key
  first: `email:you@example.com` → `leon`.
- **Forwarding.** A request carrying one of the edge's tokens goes to `ORIGIN`
  with a pass in its place: an Ed25519 JWS naming the account, which the host
  checks with `--edge-key` and `--edge-origin` (docs/HOSTING.md, "Auth").
  - Under `/mcp/api/<route>` the same token opens the host's `/api/<route>`:
    the routes behind the window, for ParCAD web signed in (web/README.md,
    "Signing in"). The library answers that page's preflights and puts the
    CORS headers on the replies, as it does for `/mcp`.
  - Under `/mcp/api/assistant` the same token reaches the built-in
    assistant's service at `ASSISTANT`, when the server has one: `…/assistant`
    is its `/assistant`, and anything below is its path as given. The request
    goes on with a pass naming the account, addressed to that service (`aud`);
    the person's own bearer as `x-parcad-bearer`, so that a job builds through
    `/mcp` as them; and `x-parcad-country` with `x-parcad-region`, the country
    Cloudflare places the request in and its subdivision, which the service
    chooses a model provider by and keeps nowhere. A page's own headers of
    those names are dropped. With `ASSISTANT` unset the route answers 404,
    which is why a window of such a server draws no assistant, and `/privacy`
    leaves out what an assistant sends and counts.
  - A static token (no colon) goes through untouched.
  - So do signed export links, the host's front page and `/api/health`.
  - While the host cannot be reached, all of these go to its spare
    (`src/reach.ts`, `spare/`; docs/HOSTING.md, "A spare") when the binding
    `SPARE` is there. `/far/` is where the host has a build done on the spare,
    and opens to the host's key alone.
  - `GET /assistant` answers anyone, from any origin, with
    `{ "assistant": true }` or `false`: whether `ASSISTANT` is set. A page
    nobody is signed in to reads it to know whether to offer the assistant.
  - The icons and fonts are the edge's own static files (`public/`, links into
    `app/public`), served before the Worker runs; a new icon goes live with
    an edge deploy.
  - With `LIST_WITHOUT_SIGN_IN=1`, a request to `/mcp` with no token goes on
    as a visitor. A host started with `--list-without-sign-in` answers its
    `initialize` and `tools/list`.
    Whatever the host refuses gets the library's 401 here, the one that
    starts a client's sign-in. The switch is off by default
    (docs/HOSTING.md, "Listing before sign-in").
  - With `GUESTS=1`, the same for a request from the addresses Claude calls
    connectors from, and from nowhere else: a host started with `--guests`
    lets a person make a first part before they sign in, on the word of the
    pass such a request goes with
    (docs/HOSTING.md, "A first part before sign-in").

```bash
bun install --frozen-lockfile
bun x tsc --noEmit
PARCAD_BIN=../target/debug/parcad bun test test   # the edge in front of a real host
```

The test starts `parcad serve --hosted` with a fresh key and `wrangler dev`
with `TEST_SIGN_IN=1`. That variable adds a sign-in which trusts any address
typed, and works only on a loopback `PUBLIC_HOST`. The test then plays an MCP
client through discovery, registration, sign-in, the token exchange and
`/mcp`. ChatGPT's sign-in runs against `test/openai-mock.ts`, which
`TEST_CHATGPT_ISSUER` points the edge at, also on a loopback `PUBLIC_HOST`
only. It sets an access code too, then restarts the edge with a new code and
with none, and checks that the old code's tokens are refused each time.
`TEST_TELEGRAM_API` points the edge at a mock of Telegram's Bot API, on a
loopback `PUBLIC_HOST` only: the test sends `send_feedback` through the edge
and reads what the bot was told to say. `ASSISTANT` points the edge at a
stand-in for the assistant's service, and `TEST_COUNTRY` (`RU`, `UA-43`), read
on a loopback `PUBLIC_HOST` only, is the country every request is taken to
come from. `TEST_SPARE`, read on a loopback `PUBLIC_HOST` only, is a second
host standing in for the spare: the last test kills the first one. The invite switch and the assistant's route are also tested on
their own, without a Worker.

## To deploy

Each of these steps belongs to the operator:

1. **Keys.** Make an Ed25519 key pair. The edge's secret `EDGE_KEY` is the
   private key, PKCS#8 in base64; the host's `--edge-key` file is the 32-byte
   public key, base64.
2. **Namespaces.** Create the two KV namespaces and put their ids in
   `wrangler.toml` under `[env.production]`.
3. **Secrets:**
   - `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`, from a Google OAuth client
     whose redirect URI is `https://mcp.parcad.dev/callback/google`;
   - `GITHUB_CLIENT_ID` and `GITHUB_CLIENT_SECRET`, from a GitHub OAuth App
     with callback `https://mcp.parcad.dev/callback/github`;
   - `CHATGPT_CLIENT_ID` (`oaiapp_…`) and `CHATGPT_CLIENT_SECRET`, from OpenAI.
     Sign in with ChatGPT is a limited trial for selected partners, so this
     starts with
     [the interest form](https://openai.com/form/sign-in-with-chatgpt-interest/).
     Ask for a confidential client (`client_secret_basic`), scopes
     `openid email`, and the callback `https://mcp.parcad.dev/callback/chatgpt`.
     [OpenAI's terms](https://openai.com/policies/sign-in-with-chatgpt-terms/)
     allow the "ChatGPT" name on the button only with OpenAI's permission, so
     it stays hidden until OpenAI issues the client;
   - `RESEND_API_KEY`, with a sending domain verified for `MAIL_FROM`: sends a
     sign-in code when Cloudflare Email Sending (`EMAIL` in `wrangler.toml`,
     `bun x wrangler email sending enable parcad.dev`) would not;
   - `TELEGRAM_BOT_TOKEN` and `TELEGRAM_CHAT_ID`: a bot and the developer's
     chat with it, where a `send_feedback` message is delivered. Without
     them none is (docs/HOSTING.md, "A message to the developer");
   - `SHARED_CHECK_KEY`, only with the automatic check of shared parts: the key
     its messages to `/p/checked` carry (docs/HOSTING.md, "Checking shared
     parts"). Without it that path is a 404;
   - `REVIEW_CODE`, only while a directory reviews the server;
   - `ASSISTANT`, a variable and no secret: where the edge reaches the
     built-in assistant's service, which is started with the same public key
     the host has. Turning it on changes `/privacy`, so tell account holders
     first, as that page promises. `ASSISTANT_ELSEWHERE = "1"` goes with a
     second provider on that service, for the countries Anthropic does not
     serve: `/privacy` names that provider only then, so set it in the same
     deploy that gives the service the key;
   - `OPENAI_APPS_CHALLENGE`, the token from OpenAI's plugin portal.

   A way in whose secrets are missing is simply not offered.
4. **Routing.** Move `mcp.parcad.dev` from the tunnel to this Worker's route,
   and give the tunnel `origin.parcad.dev` for the host. That is DNS in
   parcad-infra.
5. **The host.** Start it with
   `--edge-key FILE --edge-origin https://origin.parcad.dev`.
6. **The spare**, if there is one, before the edge that binds it:
   `bun x wrangler deploy -c spare/wrangler.toml`, with Docker running, then its
   secret `SETTINGS` (docs/HOSTING.md, "A spare"). Without one, take
   `services` out of `[env.production]`.
7. **Deploy.** `bun x wrangler deploy --env production`.

## Parts shared by link

`parcad.dev/p/*` comes to this Worker too (`src/reports.ts`). It passes a page and
its files on from the host as they are, with no sign-in, and answers one thing
itself: a report, which goes to the developer's Telegram chat with the command that
takes the part down. A host started without `--shared-at` has no such pages, and
the route answers what it answers: 404. `docs/HOSTING.md`, "Shared parts" is the
host's half.

## What the pages count

The landing page and ParCAD web post what is done on them to
`parcad.dev/counted`, which this Worker answers (`src/page-counts.ts`): a day, a
page and a name from the closed list in `src/counted.ts`, with how many. Each
name counts at most once per page load, so a number reads against `opened`.
Nothing is kept in the browser and nothing says who. The pages' half is
`client/counter.ts`, in a build that sets `VITE_PARCAD_COUNTS`; the desktop app
and anybody else's build set none and carry no counter.

```bash
bun tools/page-counts.ts --days 30
```

The same table holds how sign-ins end, by way in, under `sign_in`, for the alert
that people cannot get in (docs/HOSTING.md, "Alerts"). The printout leaves them out.

These are page loads, never people, and anyone can post a report by hand, so read
them as shares and trends. To add a name, put it in `src/counted.ts` with the
question it answers in mind, and check it is within what `/privacy` says.

The totals are in the D1 database `parcad-counts`, kept in the EU. A deployment of
your own makes one with `bun x wrangler d1 create parcad-counts --jurisdiction eu`,
puts its id in `wrangler.toml`, and makes the tables with `bun x wrangler d1
migrations apply COUNTS --env production --remote`, run again before each deploy
that brings a file in `migrations/`. Deploy the edge before the
site. Without the binding a report is answered and dropped.

## A notice to account holders

`/privacy` promises an email before a material change to how account data is
used. `src/mail.ts` draws one in the sign-in pages' look (`noticeMail`, beside
the sign-in code's `codeMail`), `notices/` keeps each notice that was sent, as
data, and `tools/send-notice.ts` sends one through Cloudflare Email Sending, a message a person:

```bash
bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --preview used.html   # the page a mail client draws
bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --to used.txt --send
```

Without `--send` nothing leaves, and an address is never printed. wrangler sends
it, signed in as the operator, and no more than 900 go in a day: the account's
1000 hold the sign-in codes too. A notice may have two forms: one for accounts
that hold a part, with what the change offers them, and a shorter one for
accounts that hold none. Which address is which is the operator's to work out,
from the accounts table and the host.
