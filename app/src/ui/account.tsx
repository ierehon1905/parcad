/**
 * ParCAD web's way in to an account on a hosted ParCAD, and out of it.
 *
 * Signed out, the entry is the sign-in: one press leaves for the server's
 * sign-in page, and what it does is said in its tooltip, since a panel that
 * explains before it lets anyone through is a second press for the same thing.
 * Signed in, the entry is the address the user signed in with, as an account
 * entry is everywhere, and opens what an account has to offer here: which
 * server it is on, the address an agent connects to, and the way out.
 *
 * Whatever else offers an account (the line after a save, the foot of the
 * parts list, the agent panel) answers something the user just did and goes
 * to the same sign-in, `engine.signInToAccount`.
 */

import { useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import type { AccountDoor } from "../backend";
import * as engine from "../engine";
import * as S from "../state";
import { Button } from "./components/Button";
import { Copyable } from "./components/Copyable";
import { Glass } from "./components/Glass";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

const ENTRY = "flex min-w-0 items-center gap-1.5 text-small whitespace-nowrap cursor-pointer max-md:py-2.5 max-md:pl-1";
/** What the entry says about the sign-in, as colour. */
const TONE = { out: "text-ink-dim hover:text-ink", in: "text-ink-dim hover:text-ink", ended: "text-bad" } as const;

const HINT = {
  out: (host: string) => ({
    title: "Sign in",
    text: `Opens your account on ${host}, where your AI builds. The parts you made in this browser come with you.`,
  }),
  in: (host: string) => ({ title: `Your account on ${host}`, text: "These are its parts: the ones you save here and the ones your AI builds there." }),
  ended: (host: string) => ({
    title: "Sign in again",
    text: `Your sign-in to ${host} has ended, so nothing opens or saves. What you have typed comes back with you.`,
  }),
};

export function Account({ door }: { door: AccountDoor }) {
  const open = useSignal(false);
  const ended = useSignal(false);
  const email = useSignal<string | null>(null);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, () => (open.value = false));
  useEffect(() => door.onEnded(() => (ended.value = true)), [door]);
  useEffect(() => {
    void door.who().then(
      (address) => (email.value = address),
      () => {},
    );
  }, [door]);

  const state = ended.value ? "ended" : door.signedIn ? "in" : "out";
  const initial = state === "in" ? email.value?.[0] : undefined;
  return (
    // A long address gives way to the row; the words of a way in do not.
    <div ref={host} class={`relative flex items-center ${state === "in" ? "min-w-7" : "flex-none"}`} id="account">
      <button
        type="button"
        class={`${ENTRY} ${TONE[state]}`}
        {...(open.value ? {} : tip(HINT[state](door.host)))}
        onClick={() => (state === "in" ? (open.value = !open.value) : void engine.signInToAccount())}
      >
        {/* A narrow window has no room for the address: its first letter says whose account this is, and the menu says the rest. */}
        {initial && (
          <span class="flex size-7 items-center justify-center rounded-full bg-accent-deep text-ink font-medium uppercase md:hidden">
            {initial}
          </span>
        )}
        <Icon name="account" class={`size-4 shrink-0 ${initial ? "max-md:hidden" : ""}`} />
        <span class={`max-w-[240px] overflow-hidden text-ellipsis ${state === "in" ? "max-md:hidden" : ""}`}>
          {state === "in" ? (email.value ?? "Signed in") : state === "ended" ? "Sign in again" : "Sign in"}
        </span>
      </button>
      {open.value && state === "in" && (
        <Glass variant="menu" layout="absolute top-full right-0 z-40 mt-1.5 w-[min(340px,92vw)] p-3">
          <div class="flex flex-col gap-2.5 text-small text-ink-dim">
            <div class="flex flex-col">
              {email.value && <span class="text-ink [overflow-wrap:anywhere]">{email.value}</span>}
              <span>Signed in to {door.host}</span>
            </div>
            {S.mcp.value && (
              <>
                <span>Address for your AI</span>
                <Copyable text={S.mcp.value.url} />
              </>
            )}
            <Button
              layout="self-start"
              {...tip({ title: "Sign out", text: "Brings back the parts kept in this browser. Your account's parts stay in the account." })}
              onClick={() => void engine.signOutOfAccount()}
            >
              Sign out
            </Button>
          </div>
        </Glass>
      )}
    </div>
  );
}
