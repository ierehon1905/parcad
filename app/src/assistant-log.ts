/**
 * What the assistant panel shows of one request: the steps a model took, what
 * it is doing now, and how it ended. Kept apart from the machinery that
 * fetches the events, so the rules for reading them are tested on their own.
 */

import type { AssistantEvent } from "./backend";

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
  /** The host's job building it, from when the host has taken the request. */
  job?: string;
  steps: Step[];
  /** What the model is doing between two calls: thinking, or writing the next one. */
  doing?: { label: string; chars?: number };
  /** The model's words as they arrive; kept only when no call follows them. */
  text: string;
  /** How it ended, once it has. */
  result?: { summary: string; check_first: string[]; seconds: number };
  stopped?: boolean;
  error?: string;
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
        ...exchange,
        doing: { label: "Thinking" },
        steps: exchange.steps.map((step) =>
          step.id === event.id ? { ...step, state: event.ok ? "ok" : "failed", summary: event.summary } : step,
        ),
      };
    case "done":
      return { ...exchange, doing: undefined, text: "", result: event.result };
    case "stopped":
      return { ...exchange, doing: undefined, stopped: true };
    case "error":
      return { ...exchange, doing: undefined, error: event.message };
  }
}

/** How many requests a window keeps for a reload. */
const KEPT_AT_MOST = 30;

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
      if (!ended(exchange)) return { prompt: exchange.prompt, job: exchange.job, steps: [], text: "" };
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
    return kept.exchanges.filter(
      (exchange): exchange is Exchange =>
        typeof exchange === "object" && exchange !== null && typeof (exchange as Exchange).prompt === "string" && Array.isArray((exchange as Exchange).steps),
    );
  } catch {
    return [];
  }
}
