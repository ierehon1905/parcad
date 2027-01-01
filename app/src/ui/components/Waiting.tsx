import type { ComponentChildren } from "preact";

import { ProgressBar } from "./ProgressBar";

/** What is waited for, how far it is at the end of the line, and a bar; `share` is from 0 to 1, left out where nobody knows it. */
export function Waiting({ label, far, bar = true, share }: { label: ComponentChildren; far?: string; bar?: boolean; share?: number }) {
  return (
    <div class="flex min-w-[200px] flex-col gap-1.5">
      <div class="flex flex-wrap justify-between gap-x-3">
        <span class="min-w-0 break-words">{label}</span>
        {far && <span class="shrink-0 tabular-nums">{far}</span>}
      </div>
      {bar && <ProgressBar share={share} />}
    </div>
  );
}
