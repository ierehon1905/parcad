/**
 * The open project's files, and the one the editor shows.
 *
 * Each file keeps a CodeMirror state of its own, so a tab keeps its undo
 * history, caret and scroll while another is shown; the editor view holds the
 * shown file's, and switching hands the view another state. `part.js` is the
 * entry every build runs; the others are modules it imports, read by the
 * build from here, saved or not. Machinery, like `engine.ts`; the tabs are
 * `ui/file-tabs.tsx`.
 */

import { isolateHistory } from "@codemirror/commands";
import { EditorState, type Extension, Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

import * as languageService from "./intellisense/service";
import * as S from "./state";

export const ENTRY = "part.js";

/** The files in tab order: part.js, then the files beside it, then those in folders, each by name. */
export function tabOrder(files: Iterable<string>): string[] {
  const depth = (file: string) => file.split("/").length;
  const rest = [...files].filter((file) => file !== ENTRY).sort((a, b) => depth(a) - depth(b) || a.localeCompare(b));
  return [ENTRY, ...rest];
}

/** The states of the files not shown now. */
const kept = new Map<string, EditorState>();
let extensions: Extension = [];

/** The editor's extensions, which every file's state is made with. */
export function useExtensions(ext: Extension): void {
  extensions = ext;
}

const stateFor = (text: string) => EditorState.create({ doc: text, extensions });

/** A file's text as the window holds it now. */
export function textOf(file: string): string {
  if (file === S.activeFile.peek()) return S.editor().state.doc.toString();
  if (file === ENTRY) return kept.get(ENTRY)?.doc.toString() ?? S.docSource.peek();
  return S.fileTexts.peek()[file] ?? "";
}

/** part.js as the window holds it now. */
export function partText(): string {
  return textOf(ENTRY);
}

/** part.js's editor state, for what reads its syntax tree: the treatment calls a build instruments. */
export function partState(): EditorState {
  return S.activeFile.peek() === ENTRY ? S.editor().state : (kept.get(ENTRY) ?? stateFor(S.docSource.peek()));
}

/** Every file but part.js, as the window holds it now. */
export function moduleTexts(): Record<string, string> {
  const texts: Record<string, string> = {};
  for (const file of S.fileNames.peek()) if (file !== ENTRY) texts[file] = textOf(file);
  return texts;
}

/** Show `file` in the editor, keeping the shown one's state for its return. */
export function show(file: string): void {
  const view = S.editor();
  const active = S.activeFile.peek();
  if (file === active || !S.fileNames.peek().includes(file)) return;
  kept.set(active, view.state);
  const next = kept.get(file) ?? stateFor(textOf(file));
  kept.delete(file);
  view.setState(next);
  S.activeFile.value = file;
  languageService.setActive(file);
}

/** A typed change in the shown file, as the editor reports it. */
export function edited(text: string): void {
  const active = S.activeFile.peek();
  if (active === ENTRY) S.docSource.value = text;
  else S.fileTexts.value = { ...S.fileTexts.peek(), [active]: text };
}

/**
 * The modules of a project just opened, as they are on disk. part.js goes
 * through the editor, as it always has, once it is shown.
 */
export function load(files: Record<string, string>): void {
  if (S.activeFile.peek() !== ENTRY) show(ENTRY);
  kept.clear();
  S.fileNames.value = tabOrder(Object.keys(files));
  S.savedFiles.value = { ...files };
  S.fileTexts.value = { ...files };
  S.removedFiles.value = [];
  S.failedFile.value = undefined;
  languageService.setProject(ENTRY, { ...files, [ENTRY]: S.docSource.peek() });
}

/** The modules as just written to disk. */
export function markSaved(files: Record<string, string>): void {
  S.savedFiles.value = { ...files };
  S.removedFiles.value = [];
}

/**
 * Modules an agent or another window put on screen. A module the editor is
 * showing is changed as an ordinary edit, which lands in its undo history.
 */
export function applyRemote(files: Record<string, string>): void {
  const names = new Set(Object.keys(files));
  const active = S.activeFile.peek();
  // A module the session no longer holds was removed or renamed elsewhere.
  for (const file of S.fileNames.peek()) {
    if (file === ENTRY || names.has(file)) continue;
    if (file === active) show(ENTRY);
    kept.delete(file);
    languageService.dropFile(file);
  }
  for (const [file, text] of Object.entries(files)) {
    if (textOf(file) === text) continue;
    if (file === active) {
      const view = S.editor();
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    } else {
      kept.delete(file);
    }
    languageService.setFile(file, text);
  }
  S.fileTexts.value = { ...files };
  S.fileNames.value = tabOrder(names);
}

/**
 * Put part.js as somebody else wrote it in the editor; false when it is what the editor holds.
 *
 * An ordinary edit, deliberately: dispatched like typing, it lands in the
 * normal undo history and Cmd-Z takes an agent's change back exactly like
 * the user's own. Only the differing span is replaced, so a cursor outside
 * it stays put while the user keeps typing. The dispatch triggers the same
 * docChanged path as a keystroke — titlebar, debounce, push — and the push
 * of an applied change is a no-op on the host, which ends the ripple.
 *
 * `isolateHistory` is what makes "one Cmd-Z" true rather than usually
 * true. CodeMirror joins changes that land within half a second of each
 * other into a single undo group, so an agent edit arriving hard on the
 * heels of your own typing would be reverted *together with your typing*
 * by one undo. That used to be hidden by a slow round trip and surfaced
 * the moment the debounce dropped to 120 ms — `session.e2e.mjs` caught
 * it. An edit by another author is a separate action whoever is quick;
 * this says so instead of relying on them being slow.
 */
export function takePart(script: string, opened = false): boolean {
  const current = partText();
  if (current === script) return false;
  // part.js is not shown: it takes the edit in its own history, kept for its tab.
  if (S.activeFile.peek() !== ENTRY) show(ENTRY);
  S.editor().dispatch({
    changes: differingSpan(current, script),
    // Another part opened is not an edit of this one: nothing to undo back into.
    annotations: opened ? Transaction.addToHistory.of(false) : isolateHistory.of("full"),
  });
  return true;
}

/** The one change that turns `current` into `next`, trimmed to the span where they differ. */
export function differingSpan(current: string, next: string) {
  let from = 0;
  while (from < current.length && from < next.length && current[from] === next[from]) from++;
  let toCurrent = current.length;
  let toNext = next.length;
  while (toCurrent > from && toNext > from && current[toCurrent - 1] === next[toNext - 1]) {
    toCurrent--;
    toNext--;
  }
  return { from, to: toCurrent, insert: next.slice(from, toNext) };
}

/** Whether two sets of files hold the same paths with the same texts. */
export function sameFiles(a: Record<string, string>, b: Record<string, string>): boolean {
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((key) => a[key] === b[key]);
}

const FILE_NAME = /^[A-Za-z0-9_][\w.-]*(\/[A-Za-z0-9_][\w.-]*)*\.js$/;

/** Why `name` cannot be a new file of the project, or undefined. */
export function nameFault(name: string, except?: string): string | undefined {
  if (!name.endsWith(".js")) return "a project's files end in .js";
  if (!FILE_NAME.test(name)) return "letters, digits, _ . and -, not starting with a dot";
  if (name === ENTRY) return "part.js is the part itself";
  if (name !== except && S.fileNames.peek().includes(name)) return `${name} is already a file of this part`;
  return undefined;
}

/** A new, empty module, shown. */
export function add(name: string): void {
  if (nameFault(name)) return;
  S.fileTexts.value = { ...S.fileTexts.peek(), [name]: "" };
  S.fileNames.value = tabOrder([...S.fileNames.peek(), name]);
  S.removedFiles.value = S.removedFiles.peek().filter((f) => f !== name);
  languageService.setFile(name, "");
  show(name);
}

/**
 * A module under a new path, with every `"./from.js"` an import of another
 * file writes changed to the new path, so the part builds as it did.
 */
export function rename(from: string, to: string): void {
  if (from === to || from === ENTRY || nameFault(to, from)) return;
  const text = textOf(from);
  const shown = S.activeFile.peek() === from;
  if (shown) show(ENTRY);
  const state = kept.get(from);
  kept.delete(from);
  if (state) kept.set(to, state);
  const { [from]: _, ...rest } = S.fileTexts.peek();
  S.fileTexts.value = { ...rest, [to]: text };
  S.fileNames.value = tabOrder([...S.fileNames.peek().filter((f) => f !== from), to]);
  if (from in S.savedFiles.peek()) S.removedFiles.value = [...S.removedFiles.peek(), from];
  languageService.dropFile(from);
  languageService.setFile(to, text);
  for (const file of S.fileNames.peek()) {
    if (file === to) continue;
    const before = textOf(file);
    const after = rewriteImports(before, file, from, to);
    if (after !== before) replaceText(file, after);
  }
  if (shown) show(to);
}

/** Take a module out of the project; the save moves it into the parts folder's trash. */
export function remove(file: string): void {
  if (file === ENTRY) return;
  if (S.activeFile.peek() === file) show(ENTRY);
  kept.delete(file);
  const { [file]: _, ...rest } = S.fileTexts.peek();
  S.fileTexts.value = rest;
  S.fileNames.value = S.fileNames.peek().filter((f) => f !== file);
  if (file in S.savedFiles.peek()) S.removedFiles.value = [...S.removedFiles.peek(), file];
  languageService.dropFile(file);
}

/** A file's whole text replaced, as an edit its undo history keeps. */
function replaceText(file: string, text: string): void {
  if (file === S.activeFile.peek()) {
    const view = S.editor();
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    return;
  }
  const state = kept.get(file) ?? stateFor(textOf(file));
  kept.set(file, state.update({ changes: { from: 0, to: state.doc.length, insert: text } }).state);
  if (file === ENTRY) S.docSource.value = text;
  else S.fileTexts.value = { ...S.fileTexts.peek(), [file]: text };
  languageService.setFile(file, text);
}

/** `text` of `file` with each import of `from` pointed at `to`, written relative to `file`. */
export function rewriteImports(text: string, file: string, from: string, to: string): string {
  const relative = (target: string) => {
    const base = file.split("/").slice(0, -1);
    const parts = target.split("/");
    let common = 0;
    while (common < base.length && common < parts.length - 1 && base[common] === parts[common]) common++;
    const up = base.length - common;
    return (up ? "../".repeat(up) : "./") + parts.slice(common).join("/");
  };
  const was = relative(from);
  const now = relative(to);
  return text.replace(/(\bfrom\s*|\bimport\s*)(["'])([^"']+)\2/g, (whole, lead, quote, spec) =>
    spec === was ? `${lead}${quote}${now}${quote}` : whole,
  );
}

/** Scroll the editor to a line of a file, showing that file first. */
export function reveal(file: string, line: number): void {
  show(file);
  const view = S.editor();
  if (line > view.state.doc.lines) return;
  const at = view.state.doc.line(line).from;
  view.dispatch({ selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: "center" }) });
}
