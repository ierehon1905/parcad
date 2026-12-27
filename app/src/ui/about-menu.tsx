/**
 * The name of the app, and in a browser what is behind it: the app for this
 * computer, the source, the licences and the privacy notice. None of them is
 * about the part on screen, so none of them stands in the row.
 */

import { useSignal } from "@preact/signals";
import { useRef } from "preact/hooks";

import { accountDoor, onTheWeb } from "../backend";
import { count } from "../usage";
import { Glass } from "./components/Glass";
import { Icon } from "./icons";
import { useDismiss } from "./use-dismiss";

const REPO = "https://github.com/ierehon1905/parcad";
const NAME = "font-semibold tracking-[0.02em]";

interface Entry {
  label: string;
  href: string;
  note?: string;
  pressed?: () => void;
}

const ENTRIES: Entry[] = [
  { label: "Get the app", href: `${REPO}#install-it`, note: "Parts as files on your computer", pressed: () => count("to_download") },
  { label: "Source code", href: REPO },
  { label: "Licenses", href: "licenses/NOTICE.md" },
  ...(accountDoor ? [{ label: "Privacy", href: `https://${accountDoor.host}/privacy` }] : []),
];

export function AboutMenu() {
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, () => (open.value = false));
  if (!onTheWeb) return <span class={`${NAME} pr-0.5 max-md:hidden`}>ParCAD</span>;
  return (
    <div ref={host} class="relative max-md:hidden">
      <button
        id="about"
        type="button"
        aria-expanded={open.value}
        class={`${NAME} flex items-center gap-1 -ml-1.5 px-1.5 py-1 rounded-md border border-transparent cursor-pointer hover:border-line`}
        onClick={() => (open.value = !open.value)}
      >
        ParCAD
        <Icon name="chevron" class="size-3.5 shrink-0 text-ink-dim" />
      </button>
      {open.value && (
        <Glass variant="menu" layout="absolute top-full left-0 z-40 mt-1.5 w-[250px] p-1.5">
          {ENTRIES.map((entry) => (
            <a
              key={entry.label}
              href={entry.href}
              target="_blank"
              rel="noopener"
              class="block px-2 py-1.5 rounded-lg border border-transparent text-ink text-small hover:border-accent-edge hover:bg-accent-deep/35"
              onClick={() => {
                open.value = false;
                entry.pressed?.();
              }}
            >
              {entry.label}
              {entry.note && <span class="block text-tiny text-ink-dim mt-0.5">{entry.note}</span>}
            </a>
          ))}
        </Glass>
      )}
    </div>
  );
}
