/**
 * Which of the part's variants is on screen, and how each one stands.
 *
 * A switch and not tabs: it picks one of a few values that exclude each other,
 * one is always picked, and every name is in view, where a list would take a
 * press to show what there is. It is a list only where the names do not fit: a
 * narrow window, or more of them than the row has room for. The marks are the
 * Problems tab's: filled for measured, in its colours, and an empty ring for
 * what is not measured since the last edit. Nothing here for a part made in one.
 */

import { useSignal } from "@preact/signals";
import { useRef } from "preact/hooks";

import * as engine from "../engine";
import * as variants from "../variant-sweep";
import { Glass } from "./components/Glass";
import { SEGMENT_TROUGH, Toggle } from "./components/Toggle";
import { Icon } from "./icons";
import { standingOf, standingText, type Standing } from "./problems";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

/** Characters of names the titlebar has room for in a row, in a window of at least that width. */
const ROOM = [
  { characters: 34, row: "max-lg:hidden", list: "lg:hidden" },
  { characters: 52, row: "max-xl:hidden", list: "xl:hidden" },
];

const MARK: Record<Standing, string> = {
  passed: "bg-good",
  flagged: "bg-note",
  failed: "bg-bad",
  unmeasured: "border border-ink-dim",
};

function Mark({ name }: { name: string }) {
  const known = variants.known.value.get(name);
  const standing = standingOf(known);
  return <span class={`shrink-0 size-2 rounded-full ${MARK[standing]}`} role="img" aria-label={standingText(known)} />;
}

/** What sets a variant apart, as its script writes it: `compact: true`. */
function setsApart(params: Record<string, unknown>, usual: Record<string, unknown>): string {
  const own = Object.entries(params).filter(([key, value]) => JSON.stringify(value) !== JSON.stringify(usual[key]));
  return own.map(([key, value]) => `${key}: ${typeof value === "string" ? value : JSON.stringify(value)}`).join(", ");
}

export function VariantSwitch() {
  const part = variants.declared.value;
  if (!part) return null;
  const characters = part.variants.reduce((sum, { name }) => sum + name.length + 3, 0);
  const room = ROOM.find((room) => characters <= room.characters);
  return (
    <div id="variants" class="contents">
      {room && (
        <div class={room.row}>
          <InARow part={part} />
        </div>
      )}
      <div class={room?.list ?? "min-w-0"}>
        <AsAList part={part} />
      </div>
    </div>
  );
}

type Part = NonNullable<typeof variants.declared.value>;

function about(part: Part, name: string) {
  const [usual] = part.variants;
  const own = part.variants.find((variant) => variant.name === name)!;
  const apart = name === part.default ? "The part as it opens." : setsApart(own.params, usual.params);
  const now = variants.measuringNow.value === name ? "being measured" : standingText(variants.known.value.get(name));
  return { title: name, text: `${apart}\n${now[0].toUpperCase()}${now.slice(1)}.` };
}

function InARow({ part }: { part: Part }) {
  const shown = variants.shown.value;
  return (
    <div role="group" aria-label="Variant" class={SEGMENT_TROUGH}>
      {part.variants.map(({ name }) => (
        <Toggle key={name} size="segment" pressed={name === shown} onClick={() => engine.showVariant(name)} {...tip(about(part, name))}>
          <Mark name={name} />
          <span class="text-small whitespace-nowrap">{name}</span>
        </Toggle>
      ))}
    </div>
  );
}

function AsAList({ part }: { part: Part }) {
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, () => (open.value = false));
  const shown = variants.shown.value!;
  return (
    <div ref={host} class="relative min-w-0">
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open.value}
        class="flex items-center gap-1.5 max-w-[220px] px-2 py-1 bg-panel-2 text-ink border border-line rounded-md text-small
               cursor-pointer hover:border-accent max-md:max-w-[130px] max-md:px-2.5 max-md:py-2.5"
        onClick={() => (open.value = !open.value)}
        {...tip(about(part, shown))}
      >
        <Mark name={shown} />
        <span class="overflow-hidden text-ellipsis whitespace-nowrap">{shown}</span>
        <Icon name="chevron" class="size-3.5 shrink-0 text-ink-dim" />
      </button>
      {open.value && (
        <Glass
          variant="menu"
          layout="absolute top-full left-0 z-40 mt-1.5 w-max max-w-[min(420px,86vw)] max-h-[60vh] overflow-auto p-1.5
                  max-md:fixed max-md:top-12 max-md:inset-x-2 max-md:w-auto max-md:max-w-none"
        >
          <div role="listbox" aria-label="Variant">
            {part.variants.map(({ name, params }) => (
              <button
                key={name}
                type="button"
                role="option"
                aria-selected={name === shown}
                class={`flex w-full items-center gap-2.5 px-2 py-1.5 text-left rounded-lg cursor-pointer border border-transparent
                        hover:border-accent-edge hover:bg-accent-deep/35 max-md:py-2.5 ${name === shown ? "text-accent" : "text-ink"}`}
                onClick={() => {
                  open.value = false;
                  engine.showVariant(name);
                }}
              >
                <Mark name={name} />
                <span class="whitespace-nowrap">{name}</span>
                <span class="ml-auto pl-4 font-mono text-tiny text-ink-dim">{name === part.default ? "as it opens" : setsApart(params, part.variants[0].params)}</span>
              </button>
            ))}
          </div>
        </Glass>
      )}
    </div>
  );
}
