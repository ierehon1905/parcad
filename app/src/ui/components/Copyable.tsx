/** A line to paste somewhere else, with the button that copies it: a link, a command, an address. */

import { useSignal, type Signal } from "@preact/signals";

import { Button } from "./Button";

const COPIED_MS = 1500;

/** Turns `copied` on for as long as the button says so. */
export function sayCopied(copied: Signal<boolean>) {
  copied.value = true;
  window.setTimeout(() => (copied.value = false), COPIED_MS);
}

export interface CopyableProps {
  text: string;
  /** What stands for it on one line, cut where the line ends; without it the whole text shows, on as many as it takes. */
  shortly?: string;
  /** Set where something else copies the same text, for the button here to say so. */
  copied?: Signal<boolean>;
  /** Something beside it is the thing to press. */
  quiet?: boolean;
}

export function Copyable({ text, shortly, copied: shared, quiet }: CopyableProps) {
  const own = useSignal(false);
  const copied = shared ?? own;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      sayCopied(copied);
    } catch {
      // No clipboard permission: the text is on screen to select by hand.
    }
  };
  return (
    <div class="flex items-stretch gap-1.5">
      <code
        class={`flex-1 min-w-0 px-2 py-1.5 bg-well border border-line rounded-md font-mono text-tiny text-ink select-all leading-[1.45] ${
          shortly ? "flex items-center" : "[overflow-wrap:anywhere]"
        }`}
      >
        {shortly ? <span class="overflow-hidden text-ellipsis whitespace-nowrap">{shortly}</span> : text}
      </code>
      <Button variant={copied.value || quiet ? "default" : "primary"} layout="shrink-0 self-start min-w-[74px]" onClick={copy}>
        {copied.value ? "Copied" : "Copy"}
      </Button>
    </div>
  );
}
