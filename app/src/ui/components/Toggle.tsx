/**
 * A button in a bar that is either the chosen one or not.
 *
 * `pressed` reaches the DOM as `aria-pressed` and not only as a colour, so the
 * accent is not the only thing saying which one is chosen.
 */

import type { JSX } from "preact";

type Size = "group" | "segment" | "alone";

const SHAPE: Record<Size, string> = {
  group: "flex items-center gap-1.5 px-2 py-1 rounded-md border cursor-pointer",
  /** At least 28 px across and 24 high: X, Y and Z are one letter each, and a target that size is hard to hit. */
  segment: "flex items-center justify-center gap-1 min-w-7 min-h-6 px-1.5 rounded cursor-pointer",
  /** One icon on its own: stretched to what it stands beside, and a finger's size on a phone. */
  alone: "flex items-center justify-center shrink-0 w-7 min-h-7 rounded-md cursor-pointer max-md:w-10 max-md:min-h-10",
};

const OFF: Record<Size, string> = {
  /** Full ink: dimmed is how a disabled button reads, and these are live. */
  group: "text-ink border-transparent hover:border-line",
  segment: "text-ink-dim hover:text-ink",
  alone: "text-ink-dim hover:text-ink",
};

const ON: Record<Size, string> = {
  group: "text-accent bg-accent-deep/45 border-accent-edge",
  segment: "text-accent bg-accent-deep/70",
  alone: "text-accent bg-accent-deep/70",
};

export interface ToggleProps extends Omit<JSX.IntrinsicElements["button"], "class"> {
  pressed: boolean;
  size?: Size;
  /** Takes its share of the room left in the row. */
  grow?: boolean;
  /** Not to be had in this browser, and pressed it says where: what is of no use anywhere is left out instead. Not `disabled`, which Safari gives no tooltip. */
  off?: boolean;
}

export function Toggle({ pressed, size = "group", grow = false, off = false, ...rest }: ToggleProps) {
  const tone = off ? "text-ink-dim opacity-45 cursor-default!" : pressed ? ON[size] : OFF[size];
  return <button type="button" aria-pressed={pressed} aria-disabled={off || undefined} class={`${SHAPE[size]} ${tone}${grow ? " flex-auto" : ""}`} {...rest} />;
}

/** The trough a row of `segment` toggles sits in. */
export const SEGMENT_TROUGH =
  "flex items-center gap-0.5 p-0.5 rounded-md border border-line bg-panel-2/70";

