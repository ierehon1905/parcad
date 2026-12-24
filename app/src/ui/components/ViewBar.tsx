/**
 * The controls along the top of a view: what is shown on the left, how it is
 * looked at on the right. Where the two do not fit side by side the right one
 * goes under the left, so neither can lie over the other however many choices
 * either comes to hold.
 */

import type { ComponentChildren } from "preact";

export interface ViewBarProps {
  shown: ComponentChildren;
  tools: ComponentChildren;
  /** Where it sits and how big it is. */
  layout?: string;
}

/** Lets the pointer through to the part between its controls; each control takes its own presses with `pointer-events-auto`. */
export function ViewBar({ shown, tools, layout }: ViewBarProps) {
  return (
    <div class={`pointer-events-none flex min-w-0 flex-wrap content-start items-start justify-between gap-2 ${layout ?? ""}`}>
      {/* Drawn when empty too: it is what keeps the tools on the right. */}
      <div class="flex max-h-full min-h-0 flex-col items-start gap-2">{shown}</div>
      {tools}
    </div>
  );
}
