/**
 * What a button that needs an account does for a person who has none: a panel
 * that says what the sign-in is for, with one press that asks for it.
 *
 * Claude asks for a sign-in only where a call of the model's meets a 401, so
 * the press says the request in the chat and the model makes the call.
 */

import { signal, useSignal } from "@preact/signals";
import { useRef } from "preact/hooks";

import { Button } from "../ui/components/Button";
import { Glass } from "../ui/components/Glass";
import { IconButton } from "../ui/components/IconButton";
import { PanelWait } from "../ui/components/WaitBar";
import { tip } from "../ui/tooltip";
import { useDismiss } from "../ui/use-dismiss";
import { words } from "../words";
import { count } from "./tally";

/** The person on screen has not signed in, as the server last said. */
export const guest = signal(false);

let send: (text: string) => Promise<boolean> = async () => false;

/** `say` puts a request in the chat, and answers whether the chat took it. */
export function askThrough(say: (text: string) => Promise<boolean>) {
  send = say;
}

/** What a press on Sign in came to: the chat has the request, or would not take it. */
export function useAsk(request: () => string) {
  const said = useSignal<"asked" | "refused" | undefined>(undefined);
  const press = async () => {
    said.value = "asked";
    if (await send(request()).catch(() => false)) count("sign_in_asked");
    else said.value = "refused";
  };
  return { said, press };
}

const WHY = {
  share: () => ({ label: words.value.share, why: words.value.signInToShare, request: words.value.askToShare }),
  parts: () => ({ label: words.value.myParts, why: words.value.signInToKeep, request: words.value.askToKeep }),
};

/** `recheck` asks the server who is there now, and `go` does what the button does for a person who has signed in since. */
export function AsksToSignIn({ to, from, recheck, go }: { to: keyof typeof WHY; from: "left" | "right"; recheck: () => Promise<void>; go: () => void }) {
  const { label, why, request } = WHY[to]();
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  const { said, press } = useAsk(() => request);
  // Known from before, the person may have signed in since: nothing is offered until the server says who is there.
  const asking = useSignal(false);
  const toggle = async () => {
    open.value = !open.value;
    said.value = undefined;
    if (!open.value) return;
    asking.value = true;
    await recheck();
    asking.value = false;
    if (open.value && !guest.value) go();
  };
  useDismiss(host, (event) => {
    if (!open.value) return;
    event.stopPropagation();
    open.value = false;
  });
  return (
    <div ref={host} class={from === "left" ? "relative z-50" : "contents"}>
      <Glass variant="hud" layout="pointer-events-auto p-1">
        <IconButton
          icon={to}
          label={label}
          pressed={open.value}
          aria-expanded={open.value}
          onClick={() => void toggle()}
          {...(open.value ? {} : tip({ title: label }))}
        />
      </Glass>
      {open.value && (
        <Glass
          variant="menu"
          layout={`pointer-events-auto absolute top-full mt-1.5 flex w-[min(300px,calc(100vw-1rem))] flex-col gap-3 p-3.5 text-small leading-[1.5] text-ink-dim ${from === "left" ? "left-0" : "right-0"}`}
        >
          {asking.value ? (
            <PanelWait label={label} />
          ) : (
            <>
              <p class="m-0 text-pretty" aria-live="polite">
                {said.value === "asked" ? words.value.signInInChat : said.value === "refused" ? words.value.notTaken : why}
              </p>
              {!said.value && (
                <Button variant="primary" onClick={press}>
                  {words.value.signIn}
                </Button>
              )}
            </>
          )}
        </Glass>
      )}
    </div>
  );
}
