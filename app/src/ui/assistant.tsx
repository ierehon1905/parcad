/**
 * The host's own assistant: the editor pane's third tab, drawn only where the
 * host says it has one.
 *
 * A person says what they need; the steps a model takes appear as it takes
 * them, and the part appears in the view as each one saves it. The field does
 * its action on the first press, with what it costs said in a tooltip, and
 * what is left of the free allowance is counted in parts. When the allowance
 * is used up, or the assistant does not serve the person's region, the field
 * is not there to press: the reason is, with the address their own AI
 * connects to.
 */

import { signal, useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import * as assistant from "../assistant";
import type { Exchange, Step } from "../assistant-log";
import * as S from "../state";
import { Button } from "./components/Button";
import { Copyable } from "./components/Copyable";
import { tip } from "./tooltip";

/** What is typed and not sent, kept while another tab is showing. */
const draft = signal("");

const EXAMPLES = [
  "A wall hook for a 20 mm broom handle, held by two screws",
  "A box 80 × 60 × 40 mm with a lid that slips over it",
  "A phone stand that holds the screen at 60°",
];

export function Assistant() {
  const now = assistant.state.value;
  const field = useRef<HTMLTextAreaElement>(null);
  if (!now) return null;
  return (
    <div id="assistant" class="flex flex-col flex-1 min-h-0">
      <Log
        onExample={(text) => {
          draft.value = text;
          field.current?.focus();
        }}
      />
      {now.state === "ready" ? <Ask field={field} left={now.parts_left} resets={now.resets_at} /> : <Closed message={now.message} />}
    </div>
  );
}

function Log({ onExample }: { onExample: (text: string) => void }) {
  const exchanges = assistant.exchanges.value;
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => end.current?.scrollIntoView({ block: "end" }), [exchanges]);

  if (exchanges.length === 0) {
    return (
      <div class="flex flex-col flex-1 min-h-0 justify-end px-3 py-3">
        {assistant.state.value?.state === "ready" && (
          <>
            <h3 class="m-0 px-2.5 pb-1 text-tiny font-medium uppercase tracking-[0.06em] text-ink-dim">Examples</h3>
            {EXAMPLES.map((example) => (
              <button
                key={example}
                type="button"
                class="px-2.5 py-1.5 rounded-md text-left text-ink cursor-pointer hover:bg-panel-2"
                {...tip({ text: "Puts this in the field, to change before you build." })}
                onClick={() => onExample(example)}
              >
                {example}
              </button>
            ))}
          </>
        )}
      </div>
    );
  }
  return (
    <div class="flex flex-col flex-1 min-h-0 overflow-auto gap-5 px-4 py-4">
      {exchanges.map((exchange, at) => (
        <ExchangeView key={at} exchange={exchange} />
      ))}
      <div ref={end} />
    </div>
  );
}

function ExchangeView({ exchange }: { exchange: Exchange }) {
  const { result } = exchange;
  return (
    <article class="flex flex-col gap-2.5">
      {exchange.prompt && (
        <p class="self-end max-w-[88%] m-0 px-3 py-2 rounded-lg bg-panel-2 text-ink whitespace-pre-wrap [overflow-wrap:anywhere]">
          {exchange.prompt}
        </p>
      )}
      {(exchange.steps.length > 0 || exchange.doing) && (
        <ul class="flex flex-col gap-1.5 m-0 p-0 list-none">
          {exchange.steps.map((step) => (
            <StepRow key={step.id} step={step} />
          ))}
          {exchange.doing && (
            <Row dot="bg-accent animate-pulse">
              <span class="text-ink-dim">
                {exchange.doing.label}
                {exchange.doing.chars !== undefined && ` · ${exchange.doing.chars.toLocaleString("en-US")} characters`}
              </span>
            </Row>
          )}
        </ul>
      )}
      {exchange.text && <p class="m-0 text-ink whitespace-pre-wrap">{exchange.text}</p>}
      {result && (
        <>
          <p class="m-0 text-ink">{result.summary}</p>
          {result.check_first.length > 0 && (
            <ul class="flex flex-col gap-1.5 m-0 p-0 list-none">
              {result.check_first.map((check) => (
                <Row key={check} dot="bg-note">
                  <span class="text-ink">{check}</span>
                </Row>
              ))}
            </ul>
          )}
          <p class="m-0 text-tiny text-ink-dim">Done in {result.seconds} s</p>
        </>
      )}
      {exchange.stopped && <p class="m-0 text-ink-dim">Stopped. What was saved stays saved.</p>}
      {exchange.error && <p class="m-0 text-bad-ink whitespace-pre-wrap [overflow-wrap:anywhere]">{exchange.error}</p>}
    </article>
  );
}

const DOT: Record<Step["state"], string> = {
  running: "bg-accent animate-pulse",
  ok: "bg-good",
  // A build that fails on the way is the model finding out, which it then fixes: a note, and red only for the request.
  failed: "bg-note",
};

function StepRow({ step }: { step: Step }) {
  return (
    <Row dot={DOT[step.state]}>
      <span class="text-ink">{step.label}</span>
      {step.summary && <span class="ml-2 text-small text-ink-dim [overflow-wrap:anywhere]">{step.summary}</span>}
    </Row>
  );
}

function Row({ dot, children }: { dot: string; children: preact.ComponentChildren }) {
  return (
    <li class="flex items-baseline gap-2.5">
      <span class={`shrink-0 size-2 rounded-full translate-y-[-1px] ${dot}`} />
      <span class="min-w-0">{children}</span>
    </li>
  );
}

/** The field, the button that builds, and what is left of the allowance. */
function Ask({ field, left, resets }: { field: preact.RefObject<HTMLTextAreaElement>; left: number; resets: string }) {
  const working = assistant.working.value !== undefined;
  const seconds = useSignal(0);
  useEffect(() => {
    if (!working) return;
    const tick = () => (seconds.value = Math.round((Date.now() - assistant.since.peek()) / 1000));
    tick();
    const handle = window.setInterval(tick, 1000);
    return () => window.clearInterval(handle);
  }, [working]);
  useEffect(() => field.current?.focus(), []);
  // As tall as what is typed, up to the cap its class sets, so nothing scrolls inside it sooner than it must.
  useEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight + 2}px`;
  }, [draft.value]);

  const ready = !working && draft.value.trim() !== "";
  const build = () => {
    if (!ready) return;
    const prompt = draft.value.trim();
    draft.value = "";
    void assistant.ask(prompt);
  };
  const day = new Date(resets).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });

  return (
    <form
      class="flex flex-none flex-col gap-2 px-3 py-3 border-t border-line"
      onSubmit={(e) => {
        e.preventDefault();
        build();
      }}
    >
      <textarea
        ref={field}
        rows={3}
        value={draft.value}
        placeholder="Describe the part you need"
        aria-label="Describe the part you need"
        class="w-full max-h-48 px-2.5 py-2 bg-panel-2 text-ink border border-line rounded-md resize-none
               placeholder:text-ink-dim focus:outline-none focus:border-accent"
        onInput={(e) => (draft.value = e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
          e.preventDefault();
          build();
        }}
      />
      <div class="flex items-center gap-2">
        {working ? (
          <span class="flex-1 text-small text-ink-dim">Working · {seconds.value} s</span>
        ) : (
          <span
            class="flex-1 text-small text-ink-dim"
            {...tip({
              title: "Free allowance",
              text: `Whole again on ${day}. Your own AI builds here without one: its address is under your account.`,
            })}
          >
            About {left} {left === 1 ? "part" : "parts"} left this week
          </span>
        )}
        {working && (
          <Button {...tip({ title: "Stop", text: "Stops the assistant. What it has saved stays saved." })} onClick={() => assistant.stop()}>
            Stop
          </Button>
        )}
        <Button
          variant="primary"
          type="submit"
          disabled={!ready}
          {...tip({ title: "Build", key: "⏎", text: "Shift with it starts a new line." })}
        >
          Build
        </Button>
      </div>
    </form>
  );
}

/** In place of the field when no request can be taken: why, and the way that stays open. */
function Closed({ message }: { message: string }) {
  const address = S.mcp.value?.url;
  return (
    <div class="flex flex-none flex-col gap-2.5 px-4 py-3 border-t border-line text-small text-ink-dim">
      <p class="m-0 text-body text-ink">{message}</p>
      {address && (
        <>
          <span>Address for your AI</span>
          <Copyable text={address} />
        </>
      )}
    </div>
  );
}
