/**
 * The operation palette: every name in the DSL, drawn, grouped and insertable.
 *
 * A CAD toolbar normally *starts a command* — click Fillet in Fusion and a
 * dialog opens, you pick edges in the viewport, you press OK and a feature
 * appears in a tree you cannot otherwise edit. None of that shape fits here,
 * and copying it would break the rule the rest of this app is built on:
 * `part.js` is the only authoritative file. A second authoring path that wrote
 * features somewhere else would be a model the agent on the MCP endpoint cannot
 * read and the user cannot diff.
 *
 * So this toolbar does the one thing that is consistent with that. **Pressing
 * an icon writes the call into the source**, at the cursor, with its first
 * argument selected so the next keystroke replaces it. Nothing here can produce
 * a part the script does not say.
 *
 * Which turns the palette into something more useful than a shortcut: it is the
 * shared vocabulary made visible. Every entry shows the real signature, because
 * that signature is what an agent working on the same part types, and what the
 * user will see it type. A person who learns this palette has learned the
 * language the model is already speaking — the two halves of the project
 * pointed at one surface.
 *
 * The catalogue it draws is `ops.ts`; what pressing one writes is `snippet.ts`.
 */

import { useSignal, type Signal } from "@preact/signals";
import type { RefObject } from "preact";
import { useRef } from "preact/hooks";

import { type Op, type OpGroup, OP_GROUPS } from "../ops";
import { insertSnippet } from "../snippet";
import { Popup } from "./components/Popup";
import { Toggle } from "./components/Toggle";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

export function OpPalette() {
  const open = useSignal<string | undefined>(undefined);
  const bar = useRef<HTMLDivElement>(null);

  useDismiss(bar, () => (open.value = undefined));

  return (
    <div
      ref={bar}
      class="relative flex flex-none items-center gap-0.5 px-2 py-1.5 border-b border-line bg-panel-2/60 overflow-x-auto"
      // The bar scrolls sideways in a narrow window. A flyout pinned to a
      // button that has just slid out from under it would point at nothing.
      onScroll={() => (open.value = undefined)}
    >
      {OP_GROUPS.map((group) => (
        <Group key={group.id} group={group} open={open} />
      ))}
    </div>
  );
}

function Group({ group, open }: { group: OpGroup; open: Signal<string | undefined> }) {
  const host = useRef<HTMLDivElement>(null);
  const isOpen = open.value === group.id;
  return (
    <div ref={host}>
      <Toggle
        pressed={isOpen}
        {...tip({ title: group.label, text: group.blurb })}
        onClick={() => (open.value = isOpen ? undefined : group.id)}
      >
        <Icon name={group.icon} class="size-5 shrink-0" />
        <span class="text-small">{group.label}</span>
      </Toggle>
      {isOpen && (
        <Flyout
          from={host}
          group={group}
          onChoose={(op) => {
            open.value = undefined;
            insertSnippet(op.snippet);
          }}
        />
      )}
    </div>
  );
}

/** One group's ops, as a panel of rows. */
function Flyout({ from, group, onChoose }: { from: RefObject<HTMLElement>; group: OpGroup; onChoose: (op: Op) => void }) {
  return (
    <Popup from={from} layout="w-[430px] [--most:62vh] p-1.5">
      <p class="m-0 px-2 pt-1 pb-2 text-ink-dim text-tiny leading-[1.5]">{group.blurb}</p>
      {group.ops.map((op) => (
        <button
          key={op.name}
          type="button"
          class="flex w-full items-start gap-2.5 px-2 py-1.5 text-left rounded-lg cursor-pointer
                 border border-transparent text-ink-dim hover:border-accent-edge hover:bg-accent-deep/35"
          // The row already carries the signature and the sentence; the tooltip's
          // job is the one thing the row does not show — what pressing it will
          // actually write, which for `loft` is four lines.
          {...tip({
            title: `insert ${op.name}`,
            code: op.snippet,
            text: "Written at the cursor, with the first argument selected.",
          })}
          onClick={() => onChoose(op)}
        >
          <Icon name={op.icon} class="size-7 shrink-0 text-ink" />
          <span class="min-w-0 flex-1">
            <span class="block font-mono text-small text-ink [overflow-wrap:anywhere]">
              {op.signature}
            </span>
            <span class="block text-tiny leading-[1.45] mt-0.5">{op.detail}</span>
          </span>
        </button>
      ))}
    </Popup>
  );
}
