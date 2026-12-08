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

/**
 * What of the log is kept in the browser for a reload: the newest finished requests, without what was in flight.
 * A request still being built is left out: the window picks its job up again from the host and follows it afresh.
 */
export function keptLog(exchanges: readonly Exchange[]): Exchange[] {
  return exchanges
    .filter((exchange) => exchange.result !== undefined || exchange.stopped === true || exchange.error !== undefined)
    .slice(-KEPT_AT_MOST)
    .map(({ doing: _doing, ...kept }) => ({ ...kept, text: "" }));
}

/** The log as `keptLog` wrote it for `who`, or none: text that is not one, or one kept for somebody else. */
export function restoredLog(text: string | null, who: string): Exchange[] {
  if (!text) return [];
  try {
    const kept = JSON.parse(text) as { who?: unknown; exchanges?: unknown };
    if (kept.who !== who || !Array.isArray(kept.exchanges)) return [];
    return kept.exchanges.filter(
      (exchange): exchange is Exchange =>
        typeof exchange === "object" && exchange !== null && typeof (exchange as Exchange).prompt === "string" && Array.isArray((exchange as Exchange).steps),
    );
  } catch {
    return [];
  }
}
