import { useState } from "react";
import { countCopy } from "../counts";

/** Puts `text` on the clipboard. Draw `said` beside the button, never in it: a screen reader reads out no change inside a button. */
export function useCopy(text: string) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    countCopy(text);
    navigator.clipboard?.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    });
  };
  const said = (
    <span role="status" className="sr-only">
      {copied ? "Copied" : ""}
    </span>
  );
  return { copied, copy, said };
}
