/**
 * ParCAD web's way in to an account on a hosted ParCAD, and out of it.
 *
 * Signed out, the tab is its own host and its parts are this browser's. Signed
 * in, the same window shows the account an agent builds in, so the control
 * names the server: that name is the only thing on screen saying whose parts
 * these are. Both ways across load the page again, so the panel offers to save
 * the open part first, and says what stays where.
 *
 * The panel is the one place a sign-in starts. Whatever else offers an account
 * (the line after a save, the foot of the parts list, the agent panel) answers
 * something the user just did and opens this, so nothing asks on its own.
 */

import { useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import type { Carried } from "../account";
import type { AccountDoor } from "../backend";
import * as engine from "../engine";
import * as S from "../state";
import { Button } from "./components/Button";
import { Copyable } from "./components/Copyable";
import { Glass } from "./components/Glass";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

const ENTRY = "flex items-center gap-1.5 text-small whitespace-nowrap cursor-pointer";
/** What the entry says about the sign-in, as colour. */
const TONE = { out: "text-ink-dim hover:text-ink", in: "font-mono text-ink-dim hover:text-ink", ended: "text-bad" } as const;

export function Account({ door }: { door: AccountDoor }) {
  const open = S.accountPanel;
  const ended = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, () => (open.value = false));
  useEffect(() => door.onEnded(() => (ended.value = true)), [door]);

  const state = ended.value ? "ended" : door.signedIn ? "in" : "out";
  return (
    <div ref={host} class="relative flex items-center gap-3 pr-1" id="account">
      <button
        type="button"
        class={`${ENTRY} ${TONE[state]}`}
        {...(open.value ? {} : tip(HINT[state](door.host)))}
        onClick={() => (open.value = !open.value)}
      >
        <Icon name="account" class="size-4 shrink-0" />
        <span>{state === "in" ? door.host : state === "ended" ? "Sign in again" : "Sign in"}</span>
      </button>
      <span class="w-px h-[18px] bg-line" />
      {open.value && (
        <Glass variant="menu" layout="absolute top-full right-0 z-40 mt-1.5 w-[min(360px,92vw)] p-3.5">
          <Panel door={door} ended={ended.value} />
        </Glass>
      )}
    </div>
  );
}

const HINT = {
  out: (host: string) => ({ title: "Sign in", text: `Opens your account on ${host}: the parts your AI builds there, on any device.` }),
  in: (host: string) => ({ title: `Signed in to ${host}`, text: "This window shows your account's parts. They are built on that server." }),
  ended: (host: string) => ({ title: "Sign in again", text: `Your sign-in to ${host} has ended, so nothing here can be opened or saved until you do.` }),
};

function Panel({ door, ended }: { door: AccountDoor; ended: boolean }) {
  const failed = useSignal<string | undefined>(undefined);
  const leaving = useSignal(false);
  const unsaved = S.isDirty.value;

  /** Both ways across load the page again, which would drop what the editor holds unsaved. */
  const leave = (by: () => Promise<void>, saveFirst: boolean) => async () => {
    leaving.value = true;
    failed.value = undefined;
    try {
      if (saveFirst) {
        await engine.saveOpenPart();
        if (S.isDirty.peek()) throw new Error("The part could not be saved, so the page stays as it is.");
      }
      await by();
    } catch (error) {
      failed.value = (error as Error).message;
      leaving.value = false;
    }
  };

  return (
    <div class="flex flex-col gap-3 text-small text-ink-dim">
      {ended ? (
        <>
          <Heading>Your sign-in to {door.host} has ended</Heading>
          <p class="m-0 leading-[1.5]">Your parts there are as you last saved them. Sign in again to open them.</p>
          {unsaved && (
            <p class="m-0 leading-[1.5] text-ink">
              The part on screen has changes that are not saved. They come back with you when you sign in again.
            </p>
          )}
          <div class="flex gap-2">
            <Button variant="primary" disabled={leaving.value} onClick={leave(() => door.signIn(carrying("edits")), false)}>
              Sign in again
            </Button>
            <Button variant="quiet" disabled={leaving.value} onClick={leave(door.signOut, false)}>
              Sign out
            </Button>
          </div>
        </>
      ) : door.signedIn ? (
        <>
          <Heading>Signed in to {door.host}</Heading>
          <p class="m-0 leading-[1.5]">
            This window shows your account's parts: the ones you save here and the ones your AI builds through{" "}
            {door.host}. They are built on that server.
          </p>
          {S.mcp.value && (
            <div class="flex flex-col gap-1.5">
              <p class="m-0 leading-[1.5]">To let your AI build in this account, add this address to Claude, ChatGPT or another MCP client:</p>
              <Copyable text={S.mcp.value.url} />
            </div>
          )}
          <p class="m-0 leading-[1.5]">Signing out brings back the parts kept in this browser.</p>
          <Button variant="default" layout="self-start" disabled={leaving.value} onClick={leave(door.signOut, unsaved)}>
            {unsaved ? "Save and sign out" : "Sign out"}
          </Button>
        </>
      ) : (
        <>
          <Heading>Your account on {door.host}</Heading>
          <p class="m-0 leading-[1.5]">
            Sign in to open the parts your AI builds through {door.host}, here and on any device. What you save while
            signed in is kept there, and parts are built on that server.
          </p>
          <p class="m-0 leading-[1.5]">The parts in this tab stay in this browser. Signing out brings them back.</p>
          <Button variant="primary" layout="self-start" disabled={leaving.value} onClick={leave(() => door.signIn(carrying("copy")), unsaved)}>
            {unsaved ? "Save and sign in" : "Sign in"}
          </Button>
        </>
      )}
      {failed.value && <p class="m-0 text-bad whitespace-pre-wrap">{failed.value}</p>}
    </div>
  );
}

/** The open part, for the sign-in to take along. */
function carrying(as: Carried["as"]): Carried | undefined {
  const typed = engine.typedPart();
  return typed && { ...typed, as };
}

function Heading({ children }: { children: preact.ComponentChildren }) {
  return <h3 class="m-0 text-sm text-ink font-semibold">{children}</h3>;
}
