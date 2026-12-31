/**
 * The few pages a person sees while signing in, in the language of their browser (words.ts); the
 * notice and the terms are in English alone. Every client-given string is escaped.
 */

import { ENGLISH, filled, type Language } from "./words";

export const escape = (text: string): string =>
  text.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

function page(title: string, body: string, wide = false, lang = "en"): string {
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<title>${escape(title)}</title>
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="icon" href="/favicon-96.png" type="image/png" sizes="96x96">
<link rel="icon" href="/favicon-32.png" type="image/png" sizes="32x32">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<style>
@font-face{font-family:"Geist";src:url(/fonts/geist.woff2) format("woff2");font-weight:100 900;font-display:swap}
@font-face{font-family:"Geist Mono";src:url(/fonts/geist-mono.woff2) format("woff2");font-weight:100 900;font-display:swap}
/* parcad.dev's tokens and button (site/app/app.css, site/app/components/frame.tsx); the host's front page in http.rs wears the same. */
:root{--bg:#000;--panel:#0a0b0d;--field:#16181c;--line:rgb(255 255 255/.1);--line-strong:rgb(255 255 255/.18);--ink:#eef1f5;--dim:#9aa2af;--accent:#6ea8fe;--bad:#ff6b6b;
--sans:"Geist",ui-sans-serif,system-ui,sans-serif;--mono:"Geist Mono",ui-monospace,"SF Mono",Menlo,monospace}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;grid-template-columns:minmax(0,1fr);place-items:center;background:var(--bg);color:var(--ink);font:15px/1.55 var(--sans);-webkit-font-smoothing:antialiased;padding:16px}
main{width:100%;max-width:380px;background:var(--panel);border:1px solid var(--line);padding:28px}
main.wide{max-width:640px}
h2{font-size:15px;font-weight:500;margin:24px 0 6px}
ul{margin:0 0 16px;padding-left:18px;color:var(--dim)}
li{margin:0 0 6px}
strong{color:var(--ink);font-weight:500}
.brand{display:flex;align-items:center;gap:10px;font-size:15px;font-weight:500;letter-spacing:-.025em}
.brand img{width:32px;height:32px}
h1{font-size:19px;font-weight:500;margin:20px 0 6px}
p{margin:0 0 16px;color:var(--dim)}
form{margin:0}
label,.lead{display:block;font-size:13px;color:var(--dim);margin:0 0 6px}
.row{display:flex;gap:8px}
.row form{flex:1}
button,input{width:100%;height:36px}
button{font:400 11.5px/1 var(--mono);letter-spacing:.05em;text-transform:uppercase;border:1px solid var(--line-strong);background:transparent;color:var(--ink);cursor:pointer;margin-top:8px}
button:hover{background:rgb(255 255 255/.05)}
button.primary{background:var(--accent);border-color:var(--accent);color:#000}
button.primary:hover{background:#8dbbff}
button.quiet{border-color:var(--line);color:var(--dim)}
button.link{width:auto;height:auto;margin:0;padding:0;border:0;background:none;font:13px/1.55 var(--sans);letter-spacing:0;text-transform:none;color:var(--dim);text-decoration:underline;text-underline-offset:3px}
button.link:hover{background:none;color:var(--ink)}
input{font:15px var(--sans);border:1px solid var(--line-strong);background:var(--field);color:var(--ink);padding:0 12px;box-shadow:inset 0 1px 3px rgb(0 0 0/.7)}
input:focus,button:focus-visible{outline:1px solid var(--accent);outline-offset:1px}
.or{display:flex;align-items:center;gap:10px;color:var(--dim);font:11.5px var(--mono);letter-spacing:.05em;text-transform:uppercase;margin:22px 0 12px}
.or::before,.or::after{content:"";flex:1;border-top:1px solid var(--line)}
.asks{display:grid;grid-template-columns:repeat(3,1fr);gap:12px;margin:0 0 12px}
button.ask{height:auto;margin:0;padding:0 0 14px;display:flex;flex-direction:column;text-align:left;text-transform:none;letter-spacing:0;font:14px/1.45 var(--sans);background:var(--field)}
button.ask:hover{border-color:var(--accent);background:var(--field)}
.ask img{width:100%;height:auto;display:block;margin-bottom:10px}
.ask span{padding:0 14px}
@media(max-width:560px){.asks{grid-template-columns:1fr}button.ask{display:grid;grid-template-columns:96px 1fr;align-items:center;padding:0}.ask img{grid-row:1/3;width:96px;margin:0}}
.step{display:flex;align-items:center;gap:10px;font-size:16px;margin:20px 0 12px}
.step b{flex:none;display:grid;place-items:center;width:26px;height:26px;background:var(--accent);color:#000;font:13px var(--mono)}
.ask .said{margin-top:auto;padding:10px 14px 0;font:12.5px var(--mono);color:var(--dim)}
.ask img+span{margin-bottom:12px}
.ask[aria-pressed=true]{border-color:var(--accent);outline:1px solid var(--accent);outline-offset:0}
.ask[aria-pressed=true] .said{color:var(--accent)}
button.back{height:48px;margin:0;font-size:13px}
@media(max-width:560px){.ask img+span{align-self:end;margin:8px 0 4px}.ask img+span:last-child{grid-row:1/3;align-self:center;margin:8px 0}.ask .said{align-self:start;margin:0;padding:0 14px 8px}}
select{min-width:0;font:13px var(--sans);height:32px;color:var(--dim);background:var(--field);border:1px solid var(--line);padding:0 8px}
@media(max-width:560px){select{font-size:16px;max-width:55%}}
.bad{color:var(--bad)}
.opening{display:flex;align-items:center;gap:10px;margin:20px 0 0}
.opening::before{content:"";width:14px;height:14px;border:1.5px solid var(--line-strong);border-top-color:var(--accent);border-radius:50%;animation:turn .8s linear infinite}
@keyframes turn{to{transform:rotate(1turn)}}
.small{font-size:13px;margin:18px 0 0}
a{color:var(--accent);text-underline-offset:3px}
:lang(ko){word-break:keep-all}
:lang(ja){word-break:auto-phrase}
</style>
</head>
<body><main${wide ? ' class="wide"' : ""}>
<div class="brand"><img src="/favicon.svg" alt="">ParCAD</div>
${body}
</main></body>
</html>`;
}

export interface SignInChoices {
  handle: string;
  /** This page's own path and query: where "use another address" leads back to. */
  back: string;
  client: string;
  domain?: string;
  google: boolean;
  github: boolean;
  chatgpt: boolean;
  /** A code by email: only when the server can send one. */
  email: boolean;
  /** The reviewer's access code: only while REVIEW_CODE is set. */
  access: boolean;
  test: boolean;
  error?: string;
}

/** `back` when it is a sign-in page; anything else is dropped. */
const signInPage = (back: string | undefined): string | undefined => (back?.startsWith("/authorize?") ? back : undefined);

/** A link back to the sign-in page, when `back` is one. */
const startOver = (back: string | undefined, label: string): string =>
  signInPage(back) ? `<p class="small"><a href="${escape(back!)}">${label}</a></p>` : "";

/** Our own words with their `[links](/to)` drawn. */
const linked = (text: string): string => text.replace(/\[([^\]]+)\]\((\/\w+)\)/g, '<a href="$2">$1</a>');

/** A second press would replace the answer to the first, which carries the sign-in and is given once. */
const ONE_PRESS = `<script>
let pressed = -Infinity;
addEventListener("submit", (event) => {
  if (event.timeStamp - pressed < 10_000) event.preventDefault();
  else pressed = event.timeStamp;
});
addEventListener("pageshow", () => { pressed = -Infinity; });
</script>`;

export function signIn(c: SignInChoices, { tag, words: say }: Language = ENGLISH): string {
  const hidden = (method: string) =>
    `<input type="hidden" name="handle" value="${escape(c.handle)}"><input type="hidden" name="back" value="${escape(c.back)}"><input type="hidden" name="method" value="${method}">`;
  // English, or Turkish makes the capitals of GitHub `GİTHUB`.
  const provider = (method: string, label: string) =>
    `<form method="post" action="/authorize">${hidden(method)}<button class="primary" type="submit" lang="en">${label}</button></form>`;
  const who = c.domain ? `${escape(c.client)} (${escape(c.domain)})` : escape(c.client);
  const providers = [
    c.google ? provider("google", "Google") : "",
    c.github ? provider("github", "GitHub") : "",
    c.chatgpt ? provider("chatgpt", "ChatGPT") : "",
  ].join("");
  return page(
    say.signInTo,
    `<h1>${say.signIn}</h1>
<p>${filled(say.wants, { app: who })}</p>
${c.error ? `<p class="bad">${escape(c.error)}</p>` : ""}
${providers ? `<span class="lead">${say.continueWith}</span><div class="row">${providers}</div>` : ""}
${providers && c.email ? `<div class="or">${say.orByEmail}</div>` : ""}
${c.email ? `<form method="post" action="/authorize">${hidden("email")}
<label for="email">${say.address}</label>
<input id="email" type="email" name="email" required autocomplete="email">
<button type="submit">${say.sendCode}</button></form>` : ""}
${providers || c.email || c.test ? "" : `<p class="bad">No way in is set up on this server yet. Ask its operator.</p>`}
${c.test ? `<div class="or">test sign-in, local only</div><form method="post" action="/authorize">${hidden("test")}<label for="test-email">Any address</label><input id="test-email" type="email" name="email" required><button type="submit">Sign in as this address</button></form>` : ""}
<form method="post" action="/authorize">${hidden("deny")}<button class="quiet" type="submit">${say.cancel}</button></form>
${c.access ? `<form class="small" method="post" action="/authorize">${hidden("access-code")}<button class="link" type="submit">Have an access code?</button></form>` : ""}
<p class="small">${linked(say.agree)}</p>
${ONE_PRESS}`,
    false,
    tag,
  );
}

export function enterCode(state: string, email: string, back: string | undefined, { tag, words: say }: Language = ENGLISH, error?: string): string {
  return page(
    say.enterCode,
    `<h1>${say.checkEmail}</h1>
<p>${filled(say.codeSent, { email: escape(email) })}</p>
${error ? `<p class="bad">${escape(error)}</p>` : ""}
<form method="get" action="/callback/email">
<input type="hidden" name="state" value="${escape(state)}">
<label for="code">${say.code}</label>
<input id="code" name="code" inputmode="numeric" pattern="[0-9]{6}" maxlength="6" required autofocus autocomplete="one-time-code">
<button class="primary" type="submit">${say.signIn}</button></form>
${startOver(back, say.otherAddress)}
${ONE_PRESS}`,
    false,
    tag,
  );
}

/** For a code sent a second time, by Back or a reload: the first one went through. */
export function signedInAlready(site: string, { tag, words: say }: Language = ENGLISH): string {
  return page(
    say.signedIn,
    `<h1>${say.signedIn}</h1>
<p>${say.codeUsed} ${site ? say.closePage : say.goBack}</p>
${site ? `<form method="get" action="${escape(site)}"><button class="primary" type="submit">${filled(say.open, { site: escape(new URL(site).host) })}</button></form>` : ""}`,
    false,
    tag,
  );
}

/** The form for an access code, posted back with the sign-in's consent handle. */
export function accessCode(handle: string, back: string | undefined, error?: string): string {
  return page(
    "Enter your access code",
    `<h1>Access code</h1>
<p>Type the access code you were given.</p>
${error ? `<p class="bad">${escape(error)}</p>` : ""}
<form method="post" action="/authorize">
<input type="hidden" name="handle" value="${escape(handle)}"><input type="hidden" name="back" value="${escape(signInPage(back) ?? "")}"><input type="hidden" name="method" value="access-code">
<label for="code">Access code</label>
<input id="code" name="code" required autocomplete="off" autocapitalize="off" spellcheck="false">
<button class="primary" type="submit">Sign in</button></form>
${startOver(back, "Other ways to sign in")}
${ONE_PRESS}`,
  );
}

export function inviteOnly(email: string, back: string | undefined): string {
  return page(
    "Invite only",
    `<h1>Not on the list yet</h1>
<p>The hosted ParCAD is letting in invited addresses only for a while, and ${escape(email)} is not one of them.</p>
<p>ParCAD also runs free on your own computer, with nothing to sign in to: <a href="https://parcad.dev">parcad.dev</a>.</p>
${startOver(back, "Sign in with another address")}`,
  );
}

/** First requests a new account can take back to its app, each a part ParCAD has built. Their words are `first` of words.ts; the copied one names ParCAD, or the app may answer with a tool of its own. */
export const FIRST_REQUESTS = ["twisted-planter", "screw-top-jar", "knurled-knob"] as const;

/** The AI app a sign-in was for: what people call it, and where a copied request goes. */
export interface App {
  /** Null for an app we do not know. */
  name: string | null;
  /** The request goes in a new chat of it. */
  chats: boolean;
  /** Where a new chat of it opens; `typed` when what follows the address is typed in, or else the person pastes it. */
  opens?: { chat: string; typed: boolean };
}

/** Not typed in with ?q=: Claude heads a request from a link with a red warning of malicious content. */
const CLAUDE = { name: "Claude", chats: true, opens: { chat: "https://claude.ai/new", typed: false } } satisfies App;

/** Null for ParCAD web, where nobody has a chat. */
export function appOf(clientId: string): App | null {
  if (clientId.startsWith("https://parcad.dev/")) return null;
  if (clientId.startsWith("https://claude.ai/")) {
    return clientId.includes("claude-code") ? { name: "Claude Code", chats: false } : CLAUDE;
  }
  if (clientId.startsWith("https://chatgpt.com/")) {
    return clientId.includes("codex")
      ? { name: "Codex", chats: false }
      : { name: "ChatGPT", chats: true, opens: { chat: "https://chatgpt.com/?q=", typed: true } };
  }
  return { name: null, chats: false };
}

/** A new account's one stop on the way back to its app: something to ask for first. Going back is what finishes the connection. */
export function welcome(token: string, app: App, language: Language = ENGLISH): string {
  return app.opens && app.name ? opensAChat(token, app.name, app.opens, language) : copiesARequest(token, app, language);
}

const wayBack = (token: string) => `<form method="post" action="/welcome"><input type="hidden" name="t" value="${escape(token)}">`;

type First = (typeof FIRST_REQUESTS)[number];

/** A size kept on one line: `30 mm`, Russian's `30 мм` and German's `6-mm-Achse`. */
const withItsUnit = (text: string): string => text.replace(/(\d) (mm|мм)/g, "$1&nbsp;$2").replace(/(\d)-mm/g, "$1&#8209;mm");

const asked = (first: First, { first: { requests, request } }: Language) => escape(filled(request, { 0: requests[first] }));

const picturedPart = (first: First, { tag, first: { requests } }: Language) => {
  const part = requests[first];
  const shown = escape(part.charAt(0).toLocaleUpperCase(tag) + part.slice(1));
  return `<img src="/first/${first}.webp" alt="" width="200" height="200"><span>${withItsUnit(shown)}</span>`;
};

/** Puts `text` on the clipboard within a press; false where the browser will not. */
const COPY = `const copy = (text) => {
  const held = document.body.appendChild(document.createElement("textarea"));
  held.value = text;
  held.select();
  const copied = document.execCommand("copy");
  held.remove();
  return copied;
};`;

function opensAChat(token: string, name: string, { chat, typed }: NonNullable<App["opens"]>, language: Language): string {
  const say = language.words;
  const requests = FIRST_REQUESTS.map(
    (first) => `<button class="ask" type="submit" name="a" value="${first}" data-ask="${asked(first, language)}">${picturedPart(first, language)}</button>`,
  ).join("\n");
  return page(
    say.youreIn,
    `<h1>${say.makeWhat}</h1>
${wayBack(token)}
<p>${filled(typed ? say.tapOpens : say.tapCopiesAndOpens, { app: escape(name) })}</p>
<div class="asks">${requests}</div>
<button class="quiet own" type="submit">${say.ownIdea}</button></form>
<script>
${typed ? `const chat = ${JSON.stringify(chat)};
for (const ask of document.querySelectorAll(".ask")) ask.addEventListener("click", () => {
  window.open(chat + encodeURIComponent(ask.dataset.ask), "_blank", "noopener");
});` : `${COPY}
// This page goes back and finishes the connection, while the chat waits for it in a page of its own.
const opened = (copied) => window.open("/chat?t=${escape(token)}" + (copied ? "&copied" : ""), "_blank", "noopener");
for (const ask of document.querySelectorAll(".ask")) ask.addEventListener("click", () => opened(copy(ask.dataset.ask)));
document.querySelector(".own").addEventListener("click", () => opened(false));`}
</script>`,
    true,
    language.tag,
  );
}

/** On screen for the second or two in which Claude finishes connecting; nothing on it to press, since it leaves by itself. */
export function openingAChat(copied: boolean, language: Language = ENGLISH): string {
  const say = language.words;
  const named = { app: CLAUDE.name };
  return page(
    filled(say.opening, named),
    `${copied ? `<h1>${say.requestCopied}</h1><p>${filled(say.pasteAndSend, named)}</p>` : ""}
<p class="opening" role="status">${filled(say.opening, named)}</p>
<script type="module">
const ready = async () => (await fetch("/chat/ready" + location.search)).status !== 202;
const until = performance.now() + 10_000;
while (performance.now() < until && !(await ready().catch(() => false))) await new Promise((next) => setTimeout(next, 300));
location.replace(${JSON.stringify(CLAUDE.opens.chat)});
</script>`,
    false,
    language.tag,
  );
}

function copiesARequest(token: string, app: App, language: Language): string {
  const say = language.words;
  const named = { app: escape(app.name ?? "") };
  const paste = !app.name ? say.pasteInYours : filled(app.chats ? say.pasteInChat : say.pasteInApp, named);
  const requests = FIRST_REQUESTS.map(
    (first) => `<button class="ask" type="button" aria-pressed="false" data-first="${first}" data-ask="${asked(first, language)}">${picturedPart(first, language)}<span class="said" aria-live="polite">${say.copy}</span></button>`,
  ).join("\n");
  return page(
    say.youreIn,
    `<h1>${say.makeFirst}</h1>
${wayBack(token)}<input type="hidden" name="a" value="">
<h2 class="step"><b>1</b>${say.tapCopies}</h2>
<div class="asks">${requests}</div>
<h2 class="step"><b>2</b>${paste}</h2>
<button class="primary back" type="submit">${app.name ? filled(say.backTo, named) : say.backToYours}</button></form>
<script>
${COPY}
const asks = [...document.querySelectorAll(".ask")];
for (const ask of asks) ask.addEventListener("click", () => {
  const copied = copy(ask.dataset.ask);
  for (const other of asks) {
    const taken = copied && other === ask;
    other.setAttribute("aria-pressed", String(taken));
    other.querySelector(".said").textContent = taken ? ${JSON.stringify(say.copied)} : ${JSON.stringify(say.copy)};
  }
  document.querySelector("[name=a]").value = copied ? ask.dataset.first : "";
});
</script>`,
    true,
    language.tag,
  );
}

export function problem(title: string, detail: string, { tag, words: say }: Language = ENGLISH): string {
  return page(title, `<h1>${escape(title)}</h1>${detail ? `<p>${escape(detail)}</p>` : ""}<p class="small">${say.startAgain}</p>`, false, tag);
}

/** Who runs the hosted service, as the privacy notice and the terms both name it. */
const OPERATOR = "Leon Minasian, an individual in Spain";
const PRIVACY_MAIL = "privacy@parcad.dev";
const CONTACT_MAIL = "contact@parcad.dev";
const EFFECTIVE = "27 December 2026";
const PRIVACY_EFFECTIVE = "30 December 2026";

const mail = (address: string) => `<a href="mailto:${address}">${address}</a>`;

/** Who a server's assistant sends requests to: nobody without one, Anthropic alone, or a second provider where Anthropic does not serve. */
export type AssistantProviders = "none" | "anthropic" | "anthropic-and-elsewhere";

/**
 * What the hosted service keeps about a person. Every sentence is a claim about the code and the box: change them together.
 * `assistant` adds what the built-in assistant sends and counts, on a server that has one (`ASSISTANT`),
 * and names the second provider only where its service has one (`ASSISTANT_ELSEWHERE`).
 */
export function privacy(assistant: AssistantProviders = "none"): string {
  const elsewhere = assistant === "anthropic-and-elsewhere";
  return page(
    "Privacy · ParCAD",
    `<h1>Privacy</h1>
<p>Effective ${PRIVACY_EFFECTIVE}. The hosted ParCAD at mcp.parcad.dev and the site parcad.dev are run by ${OPERATOR}, who decides how the data below is used (the controller). Write to ${mail(PRIVACY_MAIL)}. The ParCAD app and <code>parcad serve</code> on your own computer send us nothing.</p>
<h2>What we keep</h2>
<ul>
<li><strong>Your email address</strong>, once Google, GitHub or a code we email you has verified it, and the random account id it opens. GitHub shows us every address on your account so that we can pick the verified primary one; we keep only that one. We keep nothing else from these services and none of their tokens. Kept until your account is deleted, and in encrypted backups for up to 14 days more.</li>
<li><strong>Sign-in records</strong>: which AI client you connected, where it asked to be sent back to, and hashes of its tokens. A sign-in from ParCAD web also holds your address, encrypted, so that the page can show which account is open. An access token lasts 7 days and a refresh token 30. For an older AI client we also keep its name, version and features for about a week, so that your chat goes on when we update the server. While you sign in by email, the address you typed is held for up to an hour after the last code, with a hash of the code for 10 minutes.</li>
<li><strong>Your parts</strong>: their scripts, up to 50 earlier versions of each, the pictures and files made from them, and the parts you delete, which wait in a trash for 30 days. They are stored on our server in Germany under your account id, never under your address. A part nobody opens, builds or saves for 30 days is deleted, unless you share it by link. A part you make before signing in is kept for about a day, then deleted. If you sign in, it moves to your account. An exported file is deleted about a day after its link was last given out, and until then the link works for anyone who has it. The server is backed up every night. An encrypted copy also goes to storage in the EU with every change, so that little is lost if the server breaks. The key to it is kept on our server and its spare. Each backup is kept for up to 14 days, so a deleted part can outlive its deletion by that long.</li>
<li><strong>Parts you share by link</strong>: when you share a part, anyone with its link can see it in 3D with its name, size and picture, download its files and take a copy with its script. The page does not say who made it. Search engines may list it only if you turn that on. A part is not deleted for being unused while you share it. When you stop sharing it or delete it, we delete the files behind the page. What people already downloaded or copied stays with them, and a backup can keep the files for up to 14 days more.</li>
<li><strong>Messages you send us</strong>: when you have your AI client send a message to the developer, we receive its text, the contact you chose to give for an answer, what the AI client said went wrong, and the AI client's name. Only if you offered a part for us to look at do we also receive its name and your account id. The message is not stored on the server; we keep it while we deal with it. When someone reports a shared part, we receive its link, what they wrote and the contact they chose to give, and deal with it the same way.</li>
${
  assistant !== "none"
    ? `<li><strong>What you ask the built-in assistant</strong>: when you type a request into the Assistant tab of ParCAD web, we send your words, and the scripts and measurements of the parts the assistant reads and builds for it, to a model provider named below, which writes the part. The request is held in the server's memory while it is built and for about an hour after, and is never written to disk or to a log. ParCAD web keeps the conversation in your browser, on your own device, until you sign out. We keep how much model use your account has had this week, as a sum of money, and the id Anthropic made for your account, both under your account id. The country your request arrives from decides ${elsewhere ? "which provider receives it" : "whether the assistant is offered"}, and is not kept.</li>\n`
    : ""
}<li><strong>How your account is used</strong>: a short record of where it stands, such as build time and exports against your limits, when it was last used, how far it has got (a part built, a file exported) and what kind of problem stopped it last. It holds the current state and no log of what you did, and nothing you wrote. Kept while your account exists.</li>
<li><strong>Network data</strong>: our network provider processes your IP address to deliver traffic and stop attacks. Our server does not log it. Its logs record start-up, errors and maintenance, with an account id at most, and are rotated out as they grow.</li>
<li><strong>Statistics</strong>: we count totals of how the service is used, by day or by week, such as tool calls, builds and their failures, calls a limit refused, how many people sign up, come back and get a file, what stops the others, which AI client accounts used (such as ChatGPT or Claude), how new accounts signed in, and the answers to the optional question "Where did you hear about ParCAD?"${
  assistant !== "none" ? ", and of the built-in assistant's requests: how many accounts made one, how many ended in a saved part, how many accounts used up their week's allowance, how many requests were refused and why, and what the model use cost by provider" : ""
}. Each total is a number for a day or a week under a name from a fixed list. None holds an IP address, email address, account id, anything you wrote or any per-person record, none is combined with data that could identify you, and none reads anything from your device. Totals are added and dropped as the service changes, always within these limits; anything beyond them is a change to this notice (see Changes).</li>
<li><strong>Visits to parcad.dev</strong>: the landing page and ParCAD web count, by the day, which pages are opened, what kind of place a visit came from (such as a search engine or an AI chat), whether the screen is a phone's and whether you are signed in, and which steps are taken, such as pressing Add to Claude, building a part or exporting a file. Each is a total under a name from a fixed list, deleted after two years. For this we set no cookie, store nothing in your browser and give your visit no id, and we keep no IP address, no account, no part and nothing you typed. A browser that sends Do Not Track or Global Privacy Control is not counted.</li>
</ul>
<p>Your parts hold whatever you or your AI client put in them, so keep other people's personal data and your own secrets out of them. We look inside a part only to run the service, to deal with abuse or a legal demand, or when you ask us to.</p>
<h2>Why</h2>
<p>To provide the service you signed up for: your account, your parts and their limits (GDPR Art. 6(1)(b)). And our legitimate interest in keeping it secure and in knowing whether it works, how people use it and how they find it: logs, abuse limits and statistics (Art. 6(1)(f)). An account needs an email address.</p>
<h2>Cookies</h2>
<p>Signing in sets two short cookies, one after the other, each gone within 10 minutes, that hold one sign-in together. They are strictly necessary, so they need no consent. There are no other cookies, and these pages load nothing from other sites.</p>
<h2>Who else handles it</h2>
<ul>
<li><strong>A network and edge provider</strong> (USA) runs the sign-in, stores the address table, the sign-in records and the encrypted backups, and carries all traffic. It also runs a spare server for us, in the EU, which works when ours cannot be reached or is busy.</li>
<li><strong>A hosting provider</strong> (Germany) hosts the server.</li>
<li><strong>An email delivery provider</strong> (USA) delivers sign-in codes, when you sign in by email, and keeps a delivery log.</li>
<li><strong>A messaging service</strong> (outside the EEA) carries a message you have your AI client send to the developer, or a report about a shared part.</li>${
  assistant !== "none"
    ? `\n<li><strong>A model provider</strong>, for the built-in assistant only: Anthropic (USA) receives what you ask and what the assistant reads and builds for it, with an id it made for your account at our request. The id lets it tell one account's requests from another's, so that misuse by one account is acted on for that account alone, and we tell it nothing else about you. ${
        elsewhere
          ? "Where Anthropic does not offer its service, OpenRouter (USA) receives it instead and passes it to the company that runs the model, DeepSeek (China). Each handles it under its own terms, and neither is given your email address."
          : "It handles it under its own terms, and is not given your email address. Where Anthropic does not offer its service, the assistant is not offered and nothing is sent."
      }</li>`
    : ""
}
</ul>
<p>The first three act on our instructions under data processing terms, and their transfers outside the EEA rely on the EU-US Data Privacy Framework or the Standard Contractual Clauses. The messaging service handles a message under its own terms, and a message holds only what you chose to put in it. Write to ${mail(PRIVACY_MAIL)} for who they are by name. Google and GitHub handle their side of a sign-in as separate controllers.</p>
<p>Your AI client (Claude, ChatGPT or another) sends us your requests and receives our replies, scripts and pictures included. Its maker is a separate controller under its own privacy policy, and never gets your email address from us.</p>
<p>We do not sell personal data or share it for advertising. We disclose it otherwise only when the law requires it, or to protect people or the service.</p>
<h2>Google user data</h2>
<p>ParCAD's use and transfer to any other app of information received from Google APIs will adhere to the <a href="https://developers.google.com/terms/api-services-user-data-policy">Google API Services User Data Policy</a>, including the Limited Use requirements. We ask Google only for <code>openid</code> and <code>email</code>, use the address only to sign you in, never use it for advertising or to train AI models, and never pass it to an AI client.</p>
<h2>Your rights</h2>
<p>You can ask for a copy of your data, or ask us to correct, export, delete or restrict it, or object to how we use it: write to ${mail(PRIVACY_MAIL)}. We confirm the request through your account's address and answer within one month. You can also complain to the Spanish Data Protection Agency (<a href="https://www.aepd.es">aepd.es</a>) or to the authority where you live.</p>
<h2>Children</h2>
<p>ParCAD hosted is not for anyone under 16. We delete an account we learn belongs to someone younger.</p>
<h2>Security</h2>
<p>Tokens and codes are stored only as hashes, and all traffic is encrypted. If a breach puts your data at risk, we tell you and the authority as the law requires.</p>
<h2>Changes</h2>
<p>We post changes here with a new date, and email account holders before a material change to how we use their data takes effect. Earlier versions are in ParCAD's public source, <code>edge/src/pages.ts</code>. The <a href="/terms">terms</a> cover the rest of using the service.</p>`,
    true,
  );
}

/** The terms of the hosted service. The liability clause keeps its exceptions: without them Spanish and German courts void it whole. */
export function terms(): string {
  return page(
    "Terms · ParCAD",
    `<h1>Terms</h1>
<p>Effective ${EFFECTIVE}. These terms are a contract between you and ${OPERATOR}, who runs the hosted ParCAD at mcp.parcad.dev. By signing in you accept them. You must be 16 or older, and if you are under 18 a parent or guardian must agree.</p>
<h2>The service</h2>
<p>ParCAD hosted is free and experimental. We may change, limit or stop it at any time. Limits apply, and a part nobody uses for 30 days is deleted. Keep your own copy of anything you need: the hosted service is not a place to store work.</p>
<h2>No warranty</h2>
<p>The service is provided as is and as available. Its geometry, measurements, fit checks and pictures can be wrong, and the AI clients that write most parts make mistakes.</p>
<h2>Check a part before you make it</h2>
<p>A part from ParCAD is a design, not a certified product. Before you print, machine, sell or use one, check its dimensions, fit, strength, material and safety yourself. Do not rely on ParCAD for a part whose failure could hurt someone or cause serious damage, such as anything load-bearing, under pressure, in a vehicle, medical or for children, without an independent engineering review.</p>
<h2>Your parts</h2>
<p>Your parts are yours. You give us only the licence we need to store, build, draw and return them to you. You confirm that you have the rights to what you put in them and that it is lawful. If you share a part by link, you also let us show it to anyone with the link, and let them download it, make it, and change a copy of it. You can stop sharing at any time. Copies already taken stay with the people who took them.</p>
<h2>Acceptable use</h2>
<p>Do not use the service for anything unlawful or to design weapons or firearm parts. Do not get around its limits, for example with extra accounts, probe or escape its sandbox, overload it, or resell access to it. Report a security problem to ${mail(CONTACT_MAIL)} rather than exploiting it.</p>
<p>Do not share a part that copies someone's work without the right to, that is dangerous or illegal, or that shows someone's personal details. We take down the page of such a part and tell its owner why. To report one, use "Report this part" on its page or write to ${mail(CONTACT_MAIL)}.</p>
<h2>Suspension and closing</h2>
<p>We may limit or close an account that breaks these terms or endangers the service, and we tell you why unless the law or security prevents it. You can stop using the service at any time and ask us to delete your account.</p>
<h2>Liability</h2>
<p>To the extent the law allows, we are not liable for indirect loss, lost data or profits, or damage from parts you make, and our total liability to you is 50 euros. Nothing here limits liability for intent or gross negligence, for death or personal injury, or anything else the law does not allow to be limited.</p>
<h2>Other services</h2>
<p>AI clients and sign-in providers are under their own terms. We are not responsible for what they do or say.</p>
<h2>Open source</h2>
<p>ParCAD is free software under the GNU AGPL 3.0. The source of the version running here is at <a href="https://github.com/ierehon1905/parcad">github.com/ierehon1905/parcad</a>.</p>
<h2>Contact</h2>
<p>Questions, notices and reports of illegal content: ${mail(CONTACT_MAIL)}. Privacy: ${mail(PRIVACY_MAIL)}, and the <a href="/privacy">privacy notice</a>.</p>
<h2>Changes and law</h2>
<p>We email account holders at least 30 days before a material change takes effect. Using the service after that means you accept it. Spanish law applies. If you are a consumer, you keep the mandatory protections and the courts of the country where you live.</p>`,
    true,
  );
}
