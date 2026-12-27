/** Something that is on or off and takes effect as it is pressed, with its words beside it. */

import type { ComponentChildren } from "preact";

export interface SwitchProps {
  on: boolean;
  onChange: (on: boolean) => void;
  children: ComponentChildren;
}

export function Switch({ on, onChange, children }: SwitchProps) {
  return (
    <label class="flex items-center gap-2.5 py-0.5 cursor-pointer text-ink max-md:py-1.5">
      <input
        type="checkbox"
        role="switch"
        class="peer sr-only"
        checked={on}
        onChange={(event) => onChange(event.currentTarget.checked)}
      />
      <span
        aria-hidden="true"
        class="relative w-8 h-[18px] shrink-0 rounded-full border border-line bg-well transition-colors duration-100
               after:absolute after:top-px after:left-px after:size-3.5 after:rounded-full after:bg-ink-dim after:transition-transform after:duration-100
               peer-checked:bg-accent-deep peer-checked:border-accent-edge peer-checked:after:bg-ink peer-checked:after:translate-x-3.5
               peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent"
      />
      <span>{children}</span>
    </label>
  );
}
