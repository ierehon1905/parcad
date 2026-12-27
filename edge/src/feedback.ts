/**
 * The last leg of `send_feedback`. The host checks a message to the developer
 * and leaves it on its reply under `_meta["parcad/courier"]`, since it has no
 * way out; the edge sends it to the developer's Telegram chat, says on the
 * reply whether it arrived, and takes the letter off. Nothing is written to
 * KV or to a log.
 * docs/HOSTING.md, "A message to the developer".
 */

import { loopbackHost, type Env } from "./env";

const COURIER_META = "parcad/courier";

/** A request longer than this is no message: `send_feedback` takes about 3,200 characters, escaped six bytes each at worst. */
const PEEK_BYTES = 64 * 1024;

/** What the host leaves for the edge to carry. `account` comes only with `about_part`. */
interface Letter {
  kind: string;
  message: string;
  contact: string | null;
  context: string | null;
  about_part: string | null;
  /** The user's words letting the developer open `about_part`. */
  opened_by: string | null;
  account: string | null;
  version: string;
  /** What the reply says once the letter has arrived, in the host's words. */
  delivered: string;
}

function asksToSend(body: string): boolean {
  if (!body.includes('"send_feedback"')) return false;
  try {
    const call = JSON.parse(body);
    return call?.method === "tools/call" && call?.params?.name === "send_feedback";
  } catch {
    return false;
  }
}

/**
 * Forward a `/mcp` request, and carry the letter when it is a `send_feedback`
 * call the host accepted. Every other request goes on unread: one with a
 * known length over PEEK_BYTES is not even buffered.
 */
export async function carrying(request: Request, env: Env, forward: (request: Request) => Promise<Response>): Promise<Response> {
  if (request.method !== "POST") return forward(request);
  const length = request.headers.get("content-length");
  if (length !== null && !(Number(length) <= PEEK_BYTES)) return forward(request);
  const body = await request.text();
  const again = new Request(request.url, { method: request.method, headers: request.headers, body });
  const response = await forward(again);
  if (!asksToSend(body)) return response;
  return carried(response, env, request.headers.get("user-agent"));
}

/** The reply with the letter delivered and taken off: plain JSON, or the one `data:` line of an SSE reply that holds it. */
async function carried(response: Response, env: Env, client: string | null): Promise<Response> {
  const type = response.headers.get("content-type") ?? "";
  const stream = type.includes("text/event-stream");
  if (!response.ok || !(stream || type.includes("application/json"))) return response;
  const text = await response.text();
  const lines = stream ? text.split("\n") : [text];
  let rewritten = false;
  for (const [at, line] of lines.entries()) {
    const json = stream ? /^data: ?(.*)$/.exec(line)?.[1] : line;
    const reply = json === undefined ? null : await delivering(json, env, client);
    if (reply === null) continue;
    lines[at] = stream ? `data: ${reply}` : reply;
    rewritten = true;
  }
  if (!rewritten) return new Response(text, response);
  const headers = new Headers(response.headers);
  headers.delete("content-length");
  headers.delete("content-encoding");
  return new Response(lines.join("\n"), { status: response.status, headers });
}

/** One JSON-RPC reply with its letter sent and removed, or null when it carries none. */
async function delivering(json: string, env: Env, client: string | null): Promise<string | null> {
  if (!json.includes(COURIER_META)) return null;
  let reply: any;
  try {
    reply = JSON.parse(json);
  } catch {
    return null;
  }
  const result = reply?.result;
  const letter: Letter | undefined = result?._meta?.[COURIER_META];
  if (!letter) return null;
  delete result._meta[COURIER_META];
  if (Object.keys(result._meta).length === 0) delete result._meta;
  if (await reached(env, letter, client)) {
    result.structuredContent = { ...result.structuredContent, delivered: true, next: letter.delivered };
    result.content = [{ type: "text", text: JSON.stringify(result.structuredContent) }];
  }
  return JSON.stringify(reply);
}

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

function written(letter: Letter, client: string | null): string {
  const lines = [letter.message, ""];
  if (letter.contact) lines.push(`Answer to: ${letter.contact}`);
  if (letter.about_part) lines.push(`Part you may open: ${letter.about_part}, account ${letter.account} ("${letter.opened_by}")`);
  if (letter.context) lines.push("", "What the model saw:", letter.context);
  lines.push("", `Sent with send_feedback, parcad ${letter.version}${client ? `, ${oneLine(client).slice(0, 120)}` : ""}.`);
  return lines.join("\n");
}

/** Telegram takes 4096 UTF-16 units a message; a letter at its longest is under 3,700 characters. */
const TELEGRAM_CHARS = 4000;

const reached = (env: Env, letter: Letter, client: string | null) =>
  toDeveloper(env, `ParCAD · ${oneLine(letter.kind)}\n\n${written(letter, client)}`);

/** How a message for the developer arrives: with no sound, and with a button under it that opens a page. */
export interface Telling {
  quiet?: boolean;
  button?: { text: string; url: string };
}

/** Whether `text` arrived, as plain text, in the developer's chat with their bot: no markup is parsed, no link is previewed. */
export async function toDeveloper(env: Env, text: string, { quiet, button }: Telling = {}): Promise<boolean> {
  if (!env.TELEGRAM_BOT_TOKEN || !env.TELEGRAM_CHAT_ID) return false;
  const api = env.TEST_TELEGRAM_API && loopbackHost(env) ? env.TEST_TELEGRAM_API : "https://api.telegram.org";
  try {
    const sent = await fetch(`${api}/bot${env.TELEGRAM_BOT_TOKEN}/sendMessage`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        chat_id: env.TELEGRAM_CHAT_ID,
        text: text.slice(0, TELEGRAM_CHARS),
        link_preview_options: { is_disabled: true },
        ...(quiet && { disable_notification: true }),
        ...(button && { reply_markup: { inline_keyboard: [[button]] } }),
      }),
    });
    if (!sent.ok) console.error(`parcad-edge: Telegram answered ${sent.status} to a message for the developer`);
    return sent.ok;
  } catch {
    return false;
  }
}
