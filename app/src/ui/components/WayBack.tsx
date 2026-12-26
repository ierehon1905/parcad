/** The way up from a screen, named by where it leads. */

import { Icon } from "../icons";

export function WayBack({ to, onClick }: { to: string; onClick: () => void }) {
  return (
    <button type="button" aria-label={`Back to ${to}`} class="-ml-1 flex h-[30px] max-w-48 cursor-pointer items-center gap-0.5 rounded pr-1.5 text-body text-ink-dim hover:text-ink" onClick={onClick}>
      <Icon name="chevron" class="size-4 shrink-0 rotate-90" />
      <span class="truncate">{to}</span>
    </button>
  );
}
