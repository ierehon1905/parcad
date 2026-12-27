/**
 * A button of the title bar: an icon and a word, with no box of its own until
 * the pointer is on it, so the row reads as words and not as a line of frames.
 */

import type { ComponentChildren, JSX } from "preact";

import { Icon, type IconName } from "../icons";

const SHAPE =
  "flex items-center gap-1.5 px-2 py-1 rounded-md border border-transparent text-small cursor-pointer " +
  "enabled:hover:border-line disabled:cursor-default max-md:px-2.5 max-md:py-2.5";

const TONE = {
  plain: "text-ink",
  /** Something is waiting to be done with it. The dot on its icon says so without the colour. */
  waiting: "text-accent",
  /** It says how things stand and has nothing to do. */
  settled: "text-ink-dim",
} as const;

export interface BarButtonProps extends Omit<JSX.IntrinsicElements["button"], "class" | "icon"> {
  icon: IconName;
  tone?: keyof typeof TONE;
  /** A narrow window and a phone show the icon alone. */
  iconWhenNarrow?: boolean;
  layout?: string;
  children: ComponentChildren;
}

export function BarButton({ icon, tone = "plain", iconWhenNarrow = false, layout = "", children, ...rest }: BarButtonProps) {
  return (
    <button type="button" class={`${SHAPE} ${TONE[tone]} ${layout}`} {...rest}>
      <span class="relative shrink-0">
        <Icon name={icon} class="size-4" />
        {tone === "waiting" && <span class="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-accent" />}
      </span>
      <span class={iconWhenNarrow ? "max-lg:sr-only" : ""}>{children}</span>
    </button>
  );
}
