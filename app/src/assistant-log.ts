/**
 * What the assistant panel shows of one request: the steps a model took, what
 * it is doing now, and how it ended. Kept apart from the machinery that
 * fetches the events, so the rules for reading them are tested on their own.
 */

import type { AssistantEvent, Question } from "./backend";

/** One call the model made, as a line of the log. */
export interface Step {
  id: string;
  label: string;
  state: "running" | "ok" | "failed";
  /** What came back, in a few words: a size and the verdicts, or the first line of an error. */
  summary: string;
}

/** One request and everything that came of it. */
export interface Exchange {
  prompt: string;
  /** The parts it belongs to, by path: the one it was typed over, and each one it wrote. */
  parts: string[];
  /** The host's job building it, from when the host has taken the request. */
  job?: string;
  steps: Step[];
  /** What the model is doing between two calls: thinking, or writing the next one. */
  doing?: { label: string; chars?: number };
  /** The model's words as they arrive; kept only when no call follows them. */
  text: string;
  /** How it ended, once it has. */
  result?: { project?: string | null; summary: string; check_first: string[]; question?: Question; seconds: number };
  stopped?: boolean;
  error?: string;
}

/** `exchange` as one of `part`'s too. */
export function about(exchange: Exchange, part: string | null | undefined): Exchange {
  return !part || exchange.parts.includes(part) ? exchange : { ...exchange, parts: [...exchange.parts, part] };
}

/** The conversation of the part that is open. A request that has no part yet is shown while it is being built. */
export function ofPart(exchanges: readonly Exchange[], open: string | undefined): Exchange[] {
  return exchanges.filter((exchange) =>
    exchange.parts.length === 0 ? open === undefined || !ended(exchange) : open !== undefined && exchange.parts.includes(open),
  );
}

/** Whether an answer to `exchange`'s question would reach the part it asks about: the one the job left, where it left one. */
export function asksAbout(exchange: Exchange, open: string | undefined): boolean {
  const left = exchange.result?.project;
  return exchange.result?.question !== undefined && (!left || left === open);
}

/** One request and how it ended, in words: what the next request about the part leans on. */
export interface Said {
  asked: string;
  answered: string;
}

/** Exchanges a request takes along. The assistant's service keeps none, and takes no more than this. */
const RECALLED = 6;

/** What was said about the open part before now, oldest first. */
export function recent(exchanges: readonly Exchange[], open: string | undefined): Said[] {
  return ofPart(exchanges, open)
    .filter(ended)
    .slice(-RECALLED)
    .map(({ prompt, result, stopped }) => {
      const asked = result?.question && `${result.question.text} (${result.question.options.join(" / ")})`;
      const answered = result ? [result.summary, asked].filter(Boolean).join(" ") : stopped ? "(stopped by the person)" : "(failed)";
      return { asked: prompt || "(asked from another device)", answered };
    });
}

/** The log once the part `from` is at `to`, or gone: a request left with no part goes with it. */
export function moved(exchanges: readonly Exchange[], from: string, to: string | undefined): Exchange[] {
  return exchanges.flatMap((exchange) => {
    if (!exchange.parts.includes(from)) return [exchange];
    const parts = exchange.parts.flatMap((part) => (part !== from ? [part] : to === undefined ? [] : [to]));
    const result = exchange.result?.project === from && to !== undefined ? { ...exchange.result, project: to } : exchange.result;
    return parts.length > 0 || !ended(exchange) ? [{ ...exchange, parts, ...(result ? { result } : {}) }] : [];
  });
}

/** `exchange` after `event`. */
export function applied(exchange: Exchange, event: AssistantEvent): Exchange {
  switch (event.type) {
    case "status":
      return { ...exchange, doing: { label: event.text } };
    case "thinking":
      return exchange.doing?.label === "Thinking" ? exchange : { ...exchange, doing: { label: "Thinking" } };
    case "writing":
      return { ...exchange, doing: { label: event.label, chars: event.chars } };
    case "text":
      return { ...exchange, doing: undefined, text: exchange.text + event.delta };
    case "tool":
      // Words before a call were the model talking to itself on the way; only the last turn's are for the person.
      return {
        ...exchange,
        doing: undefined,
        text: "",
        steps: [...exchange.steps, { id: event.id, label: event.label, state: "running", summary: "" }],
      };
    case "tool_done":
      return {
        ...about(exchange, event.ok ? event.project : undefined),
        doing: { label: "Thinking" },
        steps: exchange.steps.map((step) =>
          step.id === event.id ? { ...step, state: event.ok ? "ok" : "failed", summary: event.summary } : step,
        ),
      };
    case "done":
      return { ...about(exchange, event.result.project), doing: undefined, text: "", result: event.result };
    case "stopped":
      return { ...exchange, doing: undefined, stopped: true };
    case "error":
      return { ...exchange, doing: undefined, error: event.message };
  }
}

/** How many requests a window keeps for a reload, of every part together. */
const KEPT_AT_MOST = 100;

/** Whether a request has ended, one way or another. */
export function ended(exchange: Exchange): boolean {
  return exchange.result !== undefined || exchange.stopped === true || exchange.error !== undefined;
}

/**
 * What of the log is kept in the browser for a reload: the newest requests, without what was in flight.
 * One still being built is kept as its words and its job, whose events the host gives again from the first.
 */
export function keptLog(exchanges: readonly Exchange[]): Exchange[] {
  return exchanges
    .filter((exchange) => ended(exchange) || exchange.job !== undefined)
    .slice(-KEPT_AT_MOST)
    .map((exchange) => {
      if (!ended(exchange)) return { prompt: exchange.prompt, parts: exchange.parts, job: exchange.job, steps: [], text: "" };
      const { doing: _doing, job: _job, ...kept } = exchange;
      return { ...kept, text: "" };
    });
}

/** Whose a log is when the sign-in carries no address: one person's until it ends, which empties the log. */
export const NO_ADDRESS = "the account signed in";

/**
 * Whose the kept log is, to the person signed in as `who`. Null is a server
 * that named nobody, which may be a failed answer: a log with an address on it
 * is then `unknown`, neither shown nor dropped.
 */
export function whoseLog(text: string | null, who: string | null): "theirs" | "another" | "unknown" {
  let kept: unknown;
  try {
    kept = (JSON.parse(text ?? "null") as { who?: unknown } | null)?.who;
  } catch {}
  if (typeof kept !== "string" || kept === NO_ADDRESS || kept === who) return "theirs";
  return who === null ? "unknown" : "another";
}

/** The log as `keptLog` wrote it for `who`, or none: text that is not one, or one kept for somebody else. */
export function restoredLog(text: string | null, who: string): Exchange[] {
  if (!text) return [];
  try {
    const kept = JSON.parse(text) as { who?: unknown; exchanges?: unknown };
    if ((kept.who !== who && kept.who !== NO_ADDRESS) || !Array.isArray(kept.exchanges)) return [];
    return kept.exchanges
      .filter(
        (exchange): exchange is Exchange =>
          typeof exchange === "object" && exchange !== null && typeof (exchange as Exchange).prompt === "string" && Array.isArray((exchange as Exchange).steps),
      )
      .map((exchange) => (Array.isArray(exchange.parts) ? exchange : { ...exchange, parts: [] }))
      // One kept before a request said which part it was about belongs to no conversation, unless it may still write one.
      .filter((exchange) => exchange.parts.length > 0 || !ended(exchange));
  } catch {
    return [];
  }
}
