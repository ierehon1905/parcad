/**
 * The host's own assistant, as the window keeps it: what it has left for this
 * person, each request typed here, and what the model did about it, step by
 * step, while the part appears in the view.
 *
 * The window draws none of the part itself. A job builds through the host's
 * MCP tools as this account and names each part it writes; the window that
 * asked opens it, and follows edits to it as it follows any agent
 * (`engine.subscribeSession`). This module starts a job, follows its events
 * and stops it.
 *
 * The host keeps no request. What was asked here is kept in this browser, on
 * the person's own device, so that a reload does not empty the tab.
 */

import { effect, signal } from "@preact/signals";

import { about, applied, ended, type Exchange, keptLog, moved, NO_ADDRESS, recent, restoredLog, whoseLog } from "./assistant-log";
import { KEPT_WITH_IT as KEPT } from "./account";
import * as backend from "./backend";
import type { AssistantState } from "./backend";
import * as engine from "./engine";
import * as S from "./state";
import { count } from "./usage";

/** The host's assistant as it last described itself: null where the host has none, undefined until it has answered. */
export const state = signal<AssistantState | null | undefined>(undefined);
/** Every request of every part, oldest first: the panel shows those of the open one (`ofPart`). */
export const exchanges = signal<readonly Exchange[]>([]);
/** The job being followed, while one is. */
export const working = signal<string | undefined>(undefined);
/** What is typed and not sent, kept while another tab is showing. */
export const draft = signal("");
/** When the job being followed was asked for, to count its seconds from. */
export const since = signal(0);

const last = (change: (exchange: Exchange) => Exchange) => {
  const all = exchanges.peek();
  if (all.length > 0) exchanges.value = [...all.slice(0, -1), change(all[all.length - 1])];
};

/** Whose requests this browser is keeping; null keeps none. */
let keptFor: string | null = null;

/**
 * Bring back what this person asked here before the page was loaded again.
 * Somebody else's is dropped; while nothing can say who is signed in, what is
 * kept is neither shown nor touched, and `refresh` asks again.
 */
async function restore() {
  const door = backend.accountDoor;
  if (keptFor !== null || typeof localStorage === "undefined" || !door?.signedIn) return;
  const who = await door.who().catch(() => undefined);
  if (who === undefined) return;
  const text = localStorage.getItem(KEPT);
  const whose = whoseLog(text, who);
  if (whose === "unknown") return;
  if (whose === "another") localStorage.removeItem(KEPT);
  keptFor = who ?? NO_ADDRESS;
  exchanges.value = [...restoredLog(text, keptFor), ...exchanges.peek()];
}

effect(() => {
  const all = exchanges.value;
  if (keptFor === null || typeof localStorage === "undefined") return;
  // A browser with no room left, or none to give, keeps nothing: the tab still works for this page's life.
  try {
    localStorage.setItem(KEPT, JSON.stringify({ who: keptFor, exchanges: keptLog(all) }));
  } catch {}
});

/**
 * Put the part a job wrote in this window. An edit to the part already open
 * arrives with the session too, but only while the session is on that part:
 * what the host saved is read either way.
 */
function show(project: string) {
  const shown = S.openPath.peek() === project ? engine.settleSaved() : engine.openProject(project);
  void shown.catch(() => {});
}

/** Ask the host again. Once it has said it has an assistant, a later answer that fails takes nothing away: the tab stays for the page's life. */
async function refresh() {
  const said = await backend.assistant();
  const first = state.peek() === undefined;
  if (said !== null || first) state.value = said;
  if (said !== null && first) S.openOnAssistant();
  if (said === null) return;
  await restore();
  const starting = exchanges.peek().some((exchange) => exchange.doing !== undefined);
  const left = unfinished();
  if (watched && !starting && working.peek() === undefined && left !== undefined) void pickUp(left);
}

/** Whether `watch` has looked for a job to pick up: from then on `refresh` does, for a log that comes back late. */
let watched = false;

/** The job of the newest request kept without its end: running still, or ended since this page stopped following it. */
function unfinished(): string | undefined {
  return exchanges.peek().filter((exchange) => !ended(exchange) && exchange.job !== undefined).at(-1)?.job;
}

/** Follow `job` again from its first event, as the last exchange. */
async function pickUp(job: string) {
  since.value = Date.now();
  const asked = exchanges.peek().find((exchange) => exchange.job === job);
  const others = exchanges.peek().filter((exchange) => exchange.job !== job);
  exchanges.value = [...others, { prompt: asked?.prompt ?? "", parts: asked?.parts ?? [], job, steps: [], text: "", doing: { label: "Starting" } }];
  await follow(job);
}

/** Follow `job` to its end, into the last exchange. */
async function follow(job: string) {
  working.value = job;
  const giveUp = new AbortController();
  try {
    await backend.followAssistant(
      job,
      (event) => {
        last((exchange) => applied(exchange, event));
        // A part saved in the account is one more row of the list the sidebar keeps.
        if (event.type === "tool_done" && event.ok) void engine.reloadProjects().catch(() => {});
        if (event.type === "tool_done" && event.ok && event.project) show(event.project);
        if (event.type === "done" && event.result.project) show(event.result.project);
      },
      giveUp.signal,
    );
  } catch (failed) {
    last((exchange) => ({ ...exchange, doing: undefined, error: (failed as Error).message }));
  } finally {
    working.value = undefined;
    void engine.reloadProjects().catch(() => {});
    void engine.settleSaved().catch(() => {});
    void refresh();
  }
}

/** Show `prompt` as a request that is starting, and count its seconds from now. */
function begin(prompt: string) {
  since.value = Date.now();
  const open = S.openPath.peek();
  exchanges.value = [...exchanges.peek(), { prompt, parts: open ? [open] : [], steps: [], text: "", doing: { label: "Starting" } }];
}

/** Ask for a part in words. The part on screen is saved first: the window moves to what the assistant builds. */
export async function ask(prompt: string) {
  if (working.peek() !== undefined) return;
  count("assistant_asked");
  begin(prompt);
  await send(prompt);
}

/** Hand the last exchange's request to the host and follow what comes of it. */
async function send(prompt: string) {
  S.assistantMet.value = true;
  let job: string;
  try {
    const open = await engine.holdOpenPart();
    last((exchange) => about(exchange, open));
    job = await backend.askAssistant(prompt, open, recent(exchanges.peek(), open));
  } catch (failed) {
    last((exchange) => ({ ...exchange, doing: undefined, error: (failed as Error).message }));
    // A refusal is the allowance run out or the region closed, which the panel shows in place of the field.
    void refresh();
    return;
  }
  last((exchange) => ({ ...exchange, job }));
  await follow(job);
}

/** The part `from` is at `to` now, or gone: one just made under its name starts with an empty conversation, however the last one left. */
export function partMoved(from: string, to: string | undefined) {
  exchanges.value = moved(exchanges.peek(), from, to);
}

export function stop() {
  const job = working.peek();
  if (job !== undefined) void backend.stopAssistant(job).catch(() => {});
}

/** Resolves once the window has a part open, which a request names as the part on screen. */
function partOpen(): Promise<void> {
  return new Promise((resolve) => {
    const stop = effect(() => {
      if (S.openPath.value === undefined) return;
      queueMicrotask(() => stop());
      resolve();
    });
  });
}

/**
 * Ask the host whether it has an assistant, pick up a job this account left
 * running, and build what was typed before the sign-in that loaded this page.
 */
export function watch() {
  backend.accountDoor?.onEnded(() => (keptFor = null));
  const typed = backend.askedBeforeSignIn?.trim();
  void restore()
    .then(() => {
      // On screen before the host has answered: the person pressed for this a sign-in ago.
      if (typed) begin(typed);
    })
    .then(refresh)
    .then(async () => {
      const now = state.peek();
      const busy = now?.state === "ready" && now.job !== undefined;
      if (typed && (now?.state !== "ready" || busy)) {
        // Not to be built now: it goes back to the field, and the panel says why where it has the words.
        exchanges.value = exchanges.peek().slice(0, -1);
        draft.value = typed;
        if (!now) S.setStatus("the assistant is not answering: what you typed was not built", "failed");
      }
      watched = true;
      if (working.peek() !== undefined) return;
      const running = now?.state === "ready" ? now.job : undefined;
      const left = running ?? unfinished();
      const toBuild = typed && now?.state === "ready" && !busy;
      if (left !== undefined) {
        // What was typed is built after it: one request is followed at a time, as the last one.
        if (toBuild) exchanges.value = exchanges.peek().slice(0, -1);
        await pickUp(left);
        if (toBuild) begin(typed);
      }
      if (!toBuild) return;
      await partOpen();
      void send(typed);
    });
}
