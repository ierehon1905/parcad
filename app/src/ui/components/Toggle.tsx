/**
 * A button in a bar that is either the chosen one or not.
 *
 * `pressed` reaches the DOM as `aria-pressed` and not only as a colour, so the
 * accent is not the only thing saying which one is chosen.
 */

import type { JSX } from "preact";

type Size = "group" | "segment";

const SHAPE: Record<Size, string> = {
  group: "flex items-center gap-1.5 px-2 py-1 rounded-md border cursor-pointer",
  /** At least 28 px across and 24 high: X, Y and Z are one letter each, and a target that size is hard to hit. */
  segment: "flex items-center justify-center gap-1 min-w-7 min-h-6 px-1.5 rounded cursor-pointer",
};

const OFF: Record<Size, string> = {
  /** Full ink: dimmed is how a disabled button reads, and these are live. */
  group: "text-ink border-transparent hover:border-line",
  segment: "text-ink-dim hover:text-ink",
};

const ON: Record<Size, string> = {
  group: "text-accent bg-accent-deep/45 border-accent-edge",
  segment: "text-accent bg-accent-deep/70",
};

export interface ToggleProps extends Omit<JSX.IntrinsicElements["button"], "class"> {
  pressed: boolean;
  size?: Size;
  /** Takes its share of the room left in the row. */
  grow?: boolean;
}

export function Toggle({ pressed, size = "group", grow = false, ...rest }: ToggleProps) {
  const tone = pressed ? ON[size] : OFF[size];
  return <button type="button" aria-pressed={pressed} class={`${SHAPE[size]} ${tone}${grow ? " flex-auto" : ""}`} {...rest} />;
}

/** The trough a row of `segment` toggles sits in. */
export const SEGMENT_TROUGH =
  "flex items-center gap-0.5 p-0.5 rounded-md border border-line bg-panel-2/70";

