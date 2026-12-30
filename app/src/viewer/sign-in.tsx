/**
 * What a person who has no account reads where something needs one: what the
 * sign-in is for, with one press that asks for it.
 *
 * Claude asks for a sign-in only where a call of the model's meets a 401, so
 * the press says the request in the chat and the model makes the call.
 */

import { signal, useSignal } from "@preact/signals";

import { Button } from "../ui/components/Button";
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

/** Asks to keep the part, whatever the person came for: asked for a public link, an assistant stops to ask whether it may. */
export function SignInToKeep({ why }: { why: string }) {
  const { said, press } = useAsk(() => words.value.askToKeep);
  return (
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
  );
}
