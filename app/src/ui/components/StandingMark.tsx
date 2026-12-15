/**
 * How one of a part's variants stands, told by its shape and then by its
 * colour: a check mark, a triangle, a cross, and a ring for what is not
 * measured yet. Hidden from a screen reader, which is told the same in words.
 */

import type { JSX } from "preact";

/** By the rule a save goes by: `ui/problems.tsx`, `standingOf`. */
export type Standing = "passed" | "flagged" | "failed" | "unmeasured";

const stroke = { fill: "none", stroke: "currentColor", "stroke-linecap": "round", "stroke-linejoin": "round" } as const;

const SHAPE: Record<Standing, { tone: string; drawn: JSX.Element }> = {
  passed: { tone: "text-good", drawn: <path d="M1.8 6.4 4.6 9.1 10.2 3" {...stroke} stroke-width="1.9" /> },
  flagged: { tone: "text-note", drawn: <path d="M6 1.9 10.9 10.3H1.1Z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round" /> },
  failed: { tone: "text-bad", drawn: <path d="M2.5 2.5 9.5 9.5M9.5 2.5 2.5 9.5" {...stroke} stroke-width="2.1" /> },
  unmeasured: { tone: "text-ink-dim", drawn: <circle cx="6" cy="6" r="3.9" {...stroke} stroke-width="1.2" /> },
};

export function StandingMark({ standing }: { standing: Standing }) {
  const { tone, drawn } = SHAPE[standing];
  return (
    <svg viewBox="0 0 12 12" class={`shrink-0 size-3 ${tone}`} data-standing={standing} aria-hidden="true">
      {drawn}
    </svg>
  );
}
