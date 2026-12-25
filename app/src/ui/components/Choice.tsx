/**
 * One of a few values that exclude each other, picked by name.
 *
 * A switch where the names fit: one is always picked and every name is in
 * view, where a list would take a press to show what there is. It is a list
 * where they do not fit, never a row that scrolls or wraps.
 */

import { useSignal } from "@preact/signals";
import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { Icon } from "../icons";
import { tip } from "../tooltip";
import { useDismiss } from "../use-dismiss";
import { Glass } from "./Glass";
import { SEGMENT_TROUGH, Toggle } from "./Toggle";

export interface ChoiceOption {
  name: string;
  /** Drawn before the name. */
  mark?: ComponentChildren;
  /** Said after the name to whoever is read it rather than sees it. */
  said?: string;
  /** Beside the name in the list, which has the room. */
  detail?: string;
  tip?: { title: string; text: string };
}

/** From which width a row of names has room, as the classes that hide each form on the other side of it. */
export interface Room {
  characters: number;
  row: string;
  list: string;
}

export interface ChoiceProps {
  /** What is being chosen. */
  label: string;
  options: readonly ChoiceOption[];
  chosen: number;
  onChoose: (index: number) => void;
  /** Narrowest first: the first that has room for the names says when they are a row. */
  rooms: readonly Room[];
  /** Which way the list opens. */
  opens: "down" | "up";
}

const LIST: Record<ChoiceProps["opens"], string> = {
  down:
    "absolute top-full left-0 z-40 mt-1.5 w-max max-w-[min(420px,86vw)] max-h-[60vh] overflow-auto p-1.5 " +
    "max-md:fixed max-md:top-12 max-md:inset-x-2 max-md:w-auto max-md:max-w-none",
  up: "absolute bottom-full left-0 z-40 mb-1.5 w-max min-w-full max-w-[86vw] max-h-[50vh] overflow-auto p-1.5",
};

/** So a long list is in view whole; one with details beside its names is as wide as it can be already. */
function columnsFor(options: readonly ChoiceOption[]): string {
  if (options.some(({ detail }) => detail)) return "";
  if (options.length > 20) return "columns-3 gap-1";
  return options.length > 10 ? "columns-2 gap-1" : "";
}

/** What a segment takes beside its name, counted in characters. */
const SEGMENT_CHARACTERS = 3;

export function Choice(props: ChoiceProps) {
  const characters = props.options.reduce((sum, { name }) => sum + name.length + SEGMENT_CHARACTERS, 0);
  const room = props.rooms.find((room) => characters <= room.characters);
  return (
    <>
      {room && (
        <div class={room.row}>
          <InARow {...props} />
        </div>
      )}
      <div class={room?.list ?? "min-w-0"}>
        <AsAList {...props} />
      </div>
    </>
  );
}

function Named({ option, class: cls }: { option: ChoiceOption; class: string }) {
  return (
    <>
      {option.mark}
      <span class={cls}>{option.name}</span>
      {option.said && <span class="sr-only">, {option.said}</span>}
    </>
  );
}

function InARow({ label, options, chosen, onChoose }: ChoiceProps) {
  return (
    <div role="group" aria-label={label} class={SEGMENT_TROUGH}>
      {options.map((option, i) => (
        <Toggle key={i} size="segment" pressed={i === chosen} onClick={() => onChoose(i)} {...(option.tip ? tip(option.tip) : {})}>
          <Named option={option} class="text-small whitespace-nowrap" />
        </Toggle>
      ))}
    </div>
  );
}

/** One function for every render, so the list goes to the chosen name as it opens and not again. */
const showInList = (chosen: HTMLButtonElement | null) => chosen?.scrollIntoView({ block: "nearest" });

function AsAList({ label, options, chosen, onChoose, opens }: ChoiceProps) {
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, (event) => {
    if (!open.value) return;
    // The press or the Esc that closes the list does nothing to the part behind it.
    event.stopPropagation();
    open.value = false;
  });
  const shown = options[chosen];
  return (
    <div ref={host} class="relative min-w-0">
      <button
        type="button"
        aria-label={`${label}: ${shown.name}${shown.said ? `, ${shown.said}` : ""}`}
        aria-expanded={open.value}
        class="flex items-center gap-1.5 max-w-[220px] px-2 py-1 bg-panel-2 text-ink border border-line rounded-md text-small
               cursor-pointer hover:border-accent max-md:max-w-[130px] max-md:px-2.5 max-md:py-2.5"
        onClick={() => (open.value = !open.value)}
        {...(shown.tip ? tip(shown.tip) : {})}
      >
        <Named option={shown} class="overflow-hidden text-ellipsis whitespace-nowrap" />
        <Icon name="chevron" class="size-3.5 shrink-0 text-ink-dim" />
      </button>
      {open.value && (
        <Glass variant="menu" layout={LIST[opens]}>
          <div role="group" aria-label={label} class={columnsFor(options)}>
            {options.map((option, i) => (
              <button
                key={i}
                ref={i === chosen ? showInList : undefined}
                type="button"
                aria-pressed={i === chosen}
                class={`flex w-full items-center gap-2.5 px-2 py-1.5 text-left rounded-lg cursor-pointer border border-transparent
                        hover:border-accent-edge hover:bg-accent-deep/35 max-md:py-2.5 ${i === chosen ? "text-accent" : "text-ink"}`}
                onClick={() => {
                  open.value = false;
                  onChoose(i);
                }}
              >
                <Named option={option} class="whitespace-nowrap" />
                {option.detail && <span class="ml-auto pl-4 font-mono text-tiny text-ink-dim">{option.detail}</span>}
              </button>
            ))}
          </div>
        </Glass>
      )}
    </div>
  );
}
