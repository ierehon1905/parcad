/**
 * The host's own assistant: the editor pane's first tab, drawn only where the
 * host says it has one.
 *
 * A person says what they need; the steps a model takes appear as it takes
 * them, and the part appears in the view as each one saves it. The field does
 * its action on the first press, with what it costs said in a tooltip, and
 * what is left of the free allowance is counted in parts. When the allowance
 * is used up, or the assistant does not serve the person's region, the field
 * is not there to press: the reason is, with the address their own AI
 * connects to.
 *
 * Signed out, the field is there all the same: the press that would build
 * leaves for the sign-in with what was typed, and the page that returns
 * builds it (`assistant.watch`).
 */

import { useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import * as assistant from "../assistant";
import { asksAbout, type Exchange, ofPart, type Step } from "../assistant-log";
import { accountDoor } from "../backend";
import * as engine from "../engine";
import * as S from "../state";
import { Button } from "./components/Button";
import { Copyable } from "./components/Copyable";
import { tip } from "./tooltip";

const draft = assistant.draft;

const EXAMPLES = [
  "make me an angry matryoshka, 8 cm tall. smooth and curvy like the real wooden ones, with big angry eyebrows and a frown",
  "A wall hook for a 20 mm broom handle, held by two screws",
  "A phone stand that holds the screen at 60°",
];

export function Assistant() {
  const now = assistant.state.value;
  const field = useRef<HTMLTextAreaElement>(null);
  if (!now) return null;
  return (
    <div id="assistant" class={`flex flex-col min-h-0 ${S.askingOnPhone.value ? "flex-none" : "flex-1"}`}>
      <Log
        onExample={(text) => {
          draft.value = text;
          field.current?.focus();
        }}
      />
      {now.state === "ready" ? (
        <Ask field={field} left={now.parts_left} resets={now.resets_at} />
      ) : now.state === "offered" ? (
        <Ask field={field} />
      ) : (
        <Closed message={now.message} />
      )}
    </div>
  );
}

function Log({ onExample }: { onExample: (text: string) => void }) {
  const exchanges = ofPart(assistant.exchanges.value, S.openPath.value);
  const end = useRef<HTMLDivElement>(null);
  const hidden = S.askingOnPhone.value;
  // Only the last question is still open, and only while a request can be taken.
  const answerable = assistant.state.value?.state === "ready" && assistant.working.value === undefined;
  useEffect(() => end.current?.scrollIntoView({ block: "end" }), [assistant.exchanges.value, S.openPath.value, hidden, answerable]);
  if (hidden) return null;

  if (exchanges.length === 0) {
    const open = ["ready", "offered"].includes(assistant.state.value?.state ?? "");
    return (
      <div key="empty" class="flex flex-col flex-1 min-h-0 overflow-auto px-3 py-3">
        {/* Pushed to the foot of the pane, above the field, and scrolled when the pane is shorter than what it says. */}
        <span class="flex-1" />
        {open && (
          <>
            <h2 class="m-0 px-2.5 text-headline leading-[1.1] font-semibold tracking-[-0.02em] text-ink text-balance">
              Type it. Get the part.
            </h2>
            <p class="m-0 px-2.5 pt-2 pb-5 text-ink-dim">
              The assistant writes the part, measures it and opens it here. <span class="text-accent">Free.</span>
            </p>
            <h3 class="m-0 px-2.5 pb-1 text-tiny font-medium uppercase tracking-[0.06em] text-ink-dim">Examples</h3>
            {EXAMPLES.map((example) => (
              <button
                key={example}
                type="button"
                class="px-2.5 py-1.5 rounded-md text-left text-ink cursor-pointer hover:bg-panel-2 max-md:py-2.5"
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
    <div key="conversation" class="flex flex-col flex-1 min-h-0 overflow-auto gap-5 px-4 py-4">
      {exchanges.map((exchange, at) => (
        <ExchangeView key={at} exchange={exchange} answerable={answerable && at === exchanges.length - 1 && asksAbout(exchange, S.openPath.value)} />
      ))}
      <div ref={end} />
    </div>
  );
}

function ExchangeView({ exchange, answerable }: { exchange: Exchange; answerable: boolean }) {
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
          {result.question && <p class="m-0 text-ink">{result.question.text}</p>}
          {result.question && answerable && (
            <div class="flex flex-wrap gap-2">
              {result.question.options.map((option) => (
                <Button key={option} onClick={() => void assistant.ask(option)}>
                  {option}
                </Button>
              ))}
            </div>
          )}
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

/**
 * The field, the button that builds, and what is left of the allowance.
 * Without an allowance the page is signed out, and the button is the sign-in.
 */
const FEW_LEFT = 3;

function Ask({ field, left, resets }: { field: preact.RefObject<HTMLTextAreaElement>; left?: number; resets?: string }) {
  const working = assistant.working.value !== undefined;
  const seconds = useSignal(0);
  /** The press that leaves for the sign-in has been made, and the page has not left yet. */
  const leaving = useSignal(false);
  useEffect(() => {
    if (!working) return;
    const tick = () => (seconds.value = Math.round((Date.now() - assistant.since.peek()) / 1000));
    tick();
    const handle = window.setInterval(tick, 1000);
    return () => window.clearInterval(handle);
  }, [working]);
  // A phone answers a focused field with its keyboard, over half of a page nobody has seen yet.
  useEffect(() => {
    if (!S.narrow.peek()) field.current?.focus();
  }, []);
  // As tall as what is typed, up to the cap its class sets, so nothing scrolls inside it sooner than it must.
  const measured = useRef("");
  useEffect(() => {
    const el = field.current;
    if (!el) return;
    // Let go of its height only where it may need less: iOS scrolls the page after a field that shrinks and grows on each key.
    if (!draft.value.startsWith(measured.current)) el.style.height = "auto";
    measured.current = draft.value;
    const needed = `${el.scrollHeight + 2}px`;
    if (el.style.height !== needed) el.style.height = needed;
  }, [draft.value]);

  const ready = !working && !leaving.value && draft.value.trim() !== "";
  const build = () => {
    if (!ready) return;
    const prompt = draft.value.trim();
    if (left === undefined) {
      // Signed out, what is typed stays in the field until the page leaves with it; a sign-in that fails says why under the pane.
      leaving.value = true;
      void engine.signInToAccount(prompt).finally(() => (leaving.value = false));
      return;
    }
    draft.value = "";
    // The keyboard goes with the request, and the conversation it covered comes back to show the answer.
    if (S.narrow.peek()) field.current?.blur();
    void assistant.ask(prompt);
  };
  const day = resets && new Date(resets).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });

  // In a narrow window the button is beside the field, where it costs no row of its own; while a job runs, it is the way to stop it.
  const narrow = S.narrow.value;
  // A phone has no row to spare for what is always so: only for a request being built, a sign-in opening, or an allowance about to end.
  const worthARow = !S.keyboardUp.value && (working || leaving.value || (left !== undefined && left <= FEW_LEFT));
  const beside = narrow ? "self-stretch w-24" : undefined;
  const stopButton = (
    <Button layout={beside} {...tip({ title: "Stop", text: "Stops the assistant. What it has saved stays saved." })} onClick={() => assistant.stop()}>
      Stop
    </Button>
  );
  const buildButton =
    left === undefined ? (
      <Button
        variant="primary"
        type="submit"
        layout={beside}
        disabled={!ready}
        {...tip({
          title: "Sign in to build",
          key: "⏎",
          text: `Opens the sign-in on ${accountDoor?.host}. The page that comes back builds what you typed, in your account.`,
        })}
      >
        {/* Beside the field the words take two lines, and break where they read. */}
        Sign in{narrow ? <br /> : " "}to build
      </Button>
    ) : (
      <Button
        variant="primary"
        type="submit"
        layout={beside}
        disabled={!ready}
        {...tip({ title: "Build", key: "⏎", text: "Shift with it starts a new line." })}
      >
        Build
      </Button>
    );

  return (
    <form
      class="flex flex-none flex-col gap-2 px-3 py-3 border-t border-line max-md:gap-1.5 max-md:py-2"
      onSubmit={(e) => {
        e.preventDefault();
        build();
      }}
    >
      <div class="flex gap-2">
        <textarea
          ref={field}
          rows={narrow ? 2 : 3}
          value={draft.value}
          placeholder="Describe the part you need"
          aria-label="Describe the part you need"
          class="flex-1 min-w-0 max-h-48 px-2.5 py-2 bg-panel-2 text-ink border border-line rounded-md resize-none
                 placeholder:text-ink-dim focus:outline-none focus:border-accent max-md:max-h-32 max-md:text-field"
          onInput={(e) => (draft.value = e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
            e.preventDefault();
            build();
          }}
        />
        {narrow && (working ? stopButton : buildButton)}
      </div>
      {(!narrow || worthARow) && (
        <div class="flex items-center gap-2">
          {working ? (
            <span class="flex-1 text-small text-ink-dim">Working · {seconds.value} s</span>
          ) : left === undefined ? (
            <span class="flex-1 text-small text-ink-dim">{leaving.value ? "Opening the sign-in…" : "Free with a ParCAD account"}</span>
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
          {!narrow && working && stopButton}
          {!narrow && buildButton}
        </div>
      )}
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
