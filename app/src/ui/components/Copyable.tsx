/** A line to paste somewhere else, with the button that copies it: a link, a command, an address. */

import { useSignal } from "@preact/signals";

import { Button } from "./Button";

export function Copyable({ text }: { text: string }) {
  const copied = useSignal(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      copied.value = true;
      window.setTimeout(() => (copied.value = false), 1500);
    } catch {
      // No clipboard permission: the text is on screen to select by hand.
    }
  };
  return (
    <div class="flex items-stretch gap-1.5">
      <code
        class="flex-1 min-w-0 px-2 py-1.5 bg-well border border-line rounded-md font-mono text-tiny text-ink
               [overflow-wrap:anywhere] select-all leading-[1.45]"
      >
        {text}
      </code>
      <Button variant={copied.value ? "default" : "primary"} layout="shrink-0 self-start" onClick={copy}>
        {copied.value ? "Copied" : "Copy"}
      </Button>
    </div>
  );
}
