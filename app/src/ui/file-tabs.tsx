/**
 * The open part's files, one tab each, above the code.
 *
 * A tab is navigation between documents in one place, the code area, so the
 * files read as tabs and not as a switch: part.js first, which every build
 * starts from, then the modules it imports. A dot after a name says it is not
 * saved; a red one, that the last build failed in it. `+` makes a module and
 * asks its name in the tab itself; a double click renames one, and the
 * imports of the other files follow; the context menu removes one, into the
 * parts folder's trash when the part is saved, so there is nothing to confirm.
 */

import { useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import * as projectFiles from "../project-files";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

/** The first of these names the part does not have yet: what `+` suggests. */
function suggestedName(): string {
  const taken = new Set(S.fileNames.value);
  for (const name of ["lib.js", "bodies.js", "parts.js"]) if (!taken.has(name)) return name;
  let n = 2;
  while (taken.has(`lib${n}.js`)) n++;
  return `lib${n}.js`;
}

export function FileTabs() {
  // The file whose name is being typed: a new one (`+`) or one being renamed.
  const naming = useSignal<{ from?: string; name: string } | undefined>(undefined);
  const menu = useSignal<{ file: string; x: number; y: number } | undefined>(undefined);
  const active = S.activeFile.value;

  const commit = () => {
    const typed = naming.peek();
    if (!typed) return;
    const name = typed.name.trim();
    naming.value = undefined;
    if (projectFiles.nameFault(name, typed.from)) return;
    if (typed.from) projectFiles.rename(typed.from, name);
    else projectFiles.add(name);
  };

  return (
    <div role="tablist" aria-label="Files" class="flex flex-none items-stretch h-8 px-1 border-b border-line overflow-x-auto font-mono text-tiny">
      {S.fileNames.value.map((file) =>
        naming.value?.from === file ? (
          <NameField key={file} naming={naming} commit={commit} />
        ) : (
          <button
            key={file}
            type="button"
            role="tab"
            aria-selected={file === active}
            class={[
              "flex items-center gap-1.5 px-2.5 -mb-px border-b-2 cursor-pointer whitespace-nowrap",
              file === active ? "border-accent text-ink" : "border-transparent text-ink-dim hover:text-ink",
            ].join(" ")}
            onClick={() => projectFiles.show(file)}
            onDblClick={() => {
              if (file !== projectFiles.ENTRY) naming.value = { from: file, name: file };
            }}
            onContextMenu={(event) => {
              if (file === projectFiles.ENTRY) return;
              event.preventDefault();
              menu.value = { file, x: event.clientX, y: event.clientY };
            }}
            {...tip(
              file === projectFiles.ENTRY
                ? { title: "part.js", text: "The part: every build starts here." }
                : { title: file, text: "Double-click to rename. Right-click to remove." },
            )}
          >
            {file}
            {S.failedFile.value === file ? (
              <span class="size-1.5 rounded-full bg-bad" aria-label="the last build failed here" />
            ) : (
              (file === projectFiles.ENTRY ? S.docSource.value !== S.savedSource.value : S.fileDirty(file)) &&
              S.openPath.value !== undefined && <span class="size-1.5 rounded-full bg-ink-dim" aria-label="not saved" />
            )}
          </button>
        ),
      )}
      {naming.value && naming.value.from === undefined ? (
        <NameField naming={naming} commit={commit} />
      ) : (
        <button
          type="button"
          class="flex items-center px-2.5 text-ink-dim hover:text-ink cursor-pointer"
          onClick={() => (naming.value = { name: suggestedName() })}
          {...tip({ title: "New file", text: 'A module for part.js to import: import { … } from "./lib.js".' })}
        >
          +
        </button>
      )}
      {menu.value && <FileMenu menu={menu} onRename={(file) => (naming.value = { from: file, name: file })} />}
    </div>
  );
}

/** A file's name typed in its own tab: Enter or leaving it takes the name, Escape keeps the old one. */
function NameField({
  naming,
  commit,
}: {
  naming: ReturnType<typeof useSignal<{ from?: string; name: string } | undefined>>;
  commit: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const typed = naming.value!;
  const fault = projectFiles.nameFault(typed.name.trim(), typed.from);
  useEffect(() => {
    const field = input.current;
    if (!field) return;
    field.focus();
    // The name without its .js, ready to be typed over.
    field.setSelectionRange(0, Math.max(0, typed.name.lastIndexOf(".js")));
  }, []);
  return (
    <input
      ref={input}
      value={typed.name}
      size={Math.max(8, typed.name.length + 1)}
      aria-invalid={!!fault}
      class={`self-center mx-1 px-1.5 h-6 rounded bg-well text-ink outline-none border ${fault ? "border-bad" : "border-accent-edge"}`}
      onInput={(event) => (naming.value = { ...typed, name: (event.target as HTMLInputElement).value })}
      onKeyDown={(event) => {
        if (event.key === "Enter") commit();
        if (event.key === "Escape") naming.value = undefined;
      }}
      onBlur={commit}
      {...(fault ? tip({ text: fault }) : {})}
    />
  );
}

/** Rename and remove, for the file the menu was opened on. */
function FileMenu({
  menu,
  onRename,
}: {
  menu: ReturnType<typeof useSignal<{ file: string; x: number; y: number } | undefined>>;
  onRename: (file: string) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const close = () => (menu.value = undefined);
  useDismiss(box, close, { onResize: true });
  const { file, x, y } = menu.value!;
  const item = "block w-full px-3 py-1.5 text-left font-sans text-small text-ink hover:bg-panel-2 cursor-pointer";
  return (
    <div ref={box} role="menu" class="fixed z-50" style={{ left: `${x}px`, top: `${y}px` }}>
      <Glass variant="menu" layout="min-w-36 py-1 overflow-hidden">
        <button type="button" role="menuitem" class={item} onClick={() => (close(), onRename(file))}>
          Rename
        </button>
        <button type="button" role="menuitem" class={item} onClick={() => (close(), projectFiles.remove(file))}>
          Remove {file}
        </button>
      </Glass>
    </div>
  );
}
