/**
 * An icon as a button, square and as tall as a row of segments, so the glass it
 * sits on stands level with the glass beside it.
 *
 * With `pressed` given it switches something that stays on, and says so.
 */

import type { JSX } from "preact";

import { Icon, type IconName } from "../icons";

const SHAPE = "flex size-[30px] shrink-0 items-center justify-center rounded cursor-pointer";
const OFF = "text-ink-dim hover:text-ink";
const ON = "text-accent bg-accent-deep/70";

export interface IconButtonProps extends Omit<JSX.IntrinsicElements["button"], "class" | "icon"> {
  icon: IconName;
  /** Its name, for whoever does not see the drawing. */
  label: string;
  pressed?: boolean;
}

export function IconButton({ icon, label, pressed, ...rest }: IconButtonProps) {
  return (
    <button type="button" aria-label={label} aria-pressed={pressed} class={`${SHAPE} ${pressed ? ON : OFF}`} {...rest}>
      <Icon name={icon} class="size-4 shrink-0" />
    </button>
  );
}
