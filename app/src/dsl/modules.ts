import { runState } from "./state";
import { messageOf } from "./imports";

// ---------------------------------------------------------------------------
// A project in several files. modules.ts rewrites each file as a function
// body; these run each file once per build, in the project of the part whose
// code imports it, and say where in which file a failure is.
// ---------------------------------------------------------------------------

/** @internal How a runner reads, rewrites and compiles the files of a project. */
export interface FileHost {
  /** `file` of the project `part` names, the script's own when undefined; throws why not, naming the files there are. */
  read(part: string | undefined, file: string): string;
  /** `source` as the body it runs as (modules.ts's `readFile`), kept by its text where the runner can. */
  body(part: string | undefined, file: string, source: string, isModule: boolean): string;
  /** A function of `names` that runs `body`, named `url` in a stack. */
  compile(names: string[], body: string, url: string): (...args: unknown[]) => unknown;
}

const compileWithSourceUrl: FileHost["compile"] = (names, body, url) =>
  new Function(...names, `${body}\n//# sourceURL=${url}`) as (...args: unknown[]) => unknown;

const NO_FILES: FileHost = {
  read: (_part, file) => {
    throw new Error(`./${file} cannot be read here: build the part in parcad, where its project's files are`);
  },
  body: (_part, file) => {
    throw new Error(`${file} imports another file, which this runner cannot read: build the part in parcad`);
  },
  compile: compileWithSourceUrl,
};

/** @internal Install how this runner reads, rewrites and compiles a project's files; what is left out keeps the default. */
export function __parcadReadFilesWith(host: Partial<FileHost> | undefined): void {
  runState.fileHost = { ...NO_FILES, ...host };
  runState.fileHeader = null;
}

/** @internal Whether a script has a word that could be an `import` or `export`, the test before a runner rewrites it. */
export function __parcadUsesModules(source: string): boolean {
  return /(?:^|[^.\w$])(?:import|export)(?![\w$])/.test(source);
}

/** @internal The name a stack gives `file` of the project `part` (the script's own when undefined). */
export function __parcadFileUrl(part: string | undefined, file: string): string {
  return `${FILE_URL}${encodeURIComponent(part ?? "")}/${file}`;
}

/** @internal A function compiled by this runner's host, as every runner compiles a part and its files. */
export function __parcadCompile(names: string[], body: string, part: string | undefined, file: string) {
  return runState.fileHost.compile(names, body, __parcadFileUrl(part, file));
}

/** @internal The text `file` runs as: rewritten by the host when it imports or exports, as written otherwise. */
export function __parcadFileBody(part: string | undefined, file: string, source: string): string {
  if (!__parcadUsesModules(source)) return source;
  try {
    return runState.fileHost.body(part, file, source, false);
  } catch (e) {
    // A part whose comment says "export" is not a module: read as one, a
    // sloppy-mode construct would fail here, and the engine has its own words for it.
    if (/^\s*(?:import|export)\b/m.test(source)) throw e;
    return source;
  }
}

const FILE_URL = "parcad-file:";

/** A line of a project's file in a stack: the project (undefined for the script's own), the file, its line. */
export interface FileFrame {
  part: string | undefined;
  file: string;
  line: number;
}

/** @internal Every frame of `stack` in a file of a project, innermost first, at the line of the file itself. */
export function __parcadFrames(stack: string | undefined): FileFrame[] {
  if (!stack) return [];
  if (runState.fileHeader === null) {
    try {
      runState.fileHost.compile([], __parcadPartBody("throw new Error()"), __parcadFileUrl(undefined, "probe.js"))();
    } catch (e) {
      const at = /parcad-file:[^\s()]*?\/probe\.js:(\d+)/.exec(e instanceof Error ? (e.stack ?? "") : "");
      runState.fileHeader = at ? Number(at[1]) - 1 : undefined;
    }
  }
  if (runState.fileHeader == null) return [];
  const frames: FileFrame[] = [];
  for (const m of stack.matchAll(/parcad-file:([^/\s()]*)\/([\w./-]+?\.js):(\d+)/g)) {
    const line = Number(m[3]) - runState.fileHeader;
    if (line >= 1) frames.push({ part: m[1] ? decodeURIComponent(m[1]) : undefined, file: m[2], line });
  }
  return frames;
}

/** What one file exported, handed back by the last line `modules.ts` writes. */
class ModuleExports {
  constructor(readonly values: Record<string, unknown>) {}
}

/** @internal The last line of a rewritten module. */
export function __parcadModuleExports(values: Record<string, unknown>): ModuleExports {
  return new ModuleExports(values);
}

/** @internal What `export * from` passes on: every export but the default. */
export function __parcadStarExports(values: Record<string, unknown>): Record<string, unknown> {
  const { default: _default, ...rest } = values;
  return rest;
}

/** A refusal at a line of a file: an import that cannot be met, or a file that does not parse. */
class FileError extends Error {
  constructor(
    message: string,
    readonly part: string | undefined,
    readonly file: string,
    readonly line: number,
  ) {
    super(message);
  }
}

interface LoadedFile {
  exports: Record<string, unknown>;
  done: boolean;
}

const fileKey = (part: string | undefined, file: string) => `${part ?? ""}\0${file}`;

/** How many single-letter edits turn `a` into `b`. */
function editDistance(a: string, b: string): number {
  const row = Array.from({ length: b.length + 1 }, (_, k) => k);
  for (let i = 1; i <= a.length; i++) {
    let previous = row[0];
    row[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const kept = row[j];
      row[j] = Math.min(row[j] + 1, row[j - 1] + 1, previous + (a[i - 1] === b[j - 1] ? 0 : 1));
      previous = kept;
    }
  }
  return row[b.length];
}

/** The name nearest `wanted` among `names`, for a "did you mean". */
function nearestName(wanted: string, names: string[]): string | undefined {
  let best: string | undefined;
  let bestDistance = Infinity;
  for (const name of names) {
    const d = name.toLowerCase() === wanted.toLowerCase() ? 0 : editDistance(wanted, name);
    if (d < bestDistance) {
      best = name;
      bestDistance = d;
    }
  }
  return bestDistance <= Math.max(1, Math.floor(wanted.length / 3)) ? best : undefined;
}

/**
 * @internal What a rewritten `import` line calls: `file` of the importing
 * part's project, run the first time it is asked for, and the names `from`
 * takes from it checked before any of them is used.
 */
export function __parcadImport(from: string, file: string, names: string[] | null, line: number): Record<string, unknown> {
  const part = runState.importing[runState.importing.length - 1]?.name;
  const key = fileKey(part, file);
  let loaded = runState.loadedFiles.get(key);
  if (loaded && !loaded.done) {
    const chain = [...runState.filesRunning.slice(runState.filesRunning.indexOf(key)), key].map((k) => k.split("\0")[1]);
    throw new FileError(
      `${from} and ${file} import each other (${chain.join(" → ")}). The files of a project form layers, each importing only ` +
        `files below it: move what both need into a file neither imports, such as lib.js`,
      part,
      from,
      line,
    );
  }
  if (!loaded) {
    let source: string;
    try {
      source = runState.fileHost.read(part, file);
    } catch (e) {
      throw new FileError(`import "./${file}": ${messageOf(e)}`, part, from, line);
    }
    runState.fileSources.set(key, source);
    let body: string;
    try {
      body = runState.fileHost.body(part, file, source, true);
    } catch (e) {
      const at = e as { file?: string; line?: number };
      if (typeof at.line === "number") throw new FileError(messageOf(e), part, at.file ?? file, at.line);
      throw e;
    }
    const api = runState.partApi;
    if (!api) throw new FileError(`import "./${file}": this runner cannot run another file`, part, from, line);
    const apiNames = Object.keys(api);
    const fn = runState.fileHost.compile(apiNames, __parcadPartBody(body), __parcadFileUrl(part, file));
    loaded = { exports: {}, done: false };
    runState.loadedFiles.set(key, loaded);
    runState.filesRunning.push(key);
    let result: unknown;
    try {
      result = fn(...apiNames.map((n) => api[n]));
    } catch (e) {
      runState.loadedFiles.delete(key);
      // The import runs on its file's first line, where the bindings are hoisted;
      // the line that names it is where it was called from. Outer imports overwrite inner.
      if (typeof e === "object" && e !== null) (e as { importedFrom?: FileFrame }).importedFrom = { part, file: from, line };
      throw e;
    } finally {
      runState.filesRunning.pop();
    }
    if (!(result instanceof ModuleExports)) {
      runState.loadedFiles.delete(key);
      throw new FileError(`${file} returned before handing over its exports; a module ends with its declarations, not a return`, part, file, 1);
    }
    loaded.exports = result.values;
    loaded.done = true;
  }
  for (const name of names ?? []) {
    if (Object.prototype.hasOwnProperty.call(loaded.exports, name)) continue;
    const exported = Object.keys(loaded.exports);
    const near = nearestName(name, exported);
    const shown = exported.slice(0, 12).join(", ") + (exported.length > 12 ? `, and ${exported.length - 12} more` : "");
    throw new FileError(
      `./${file} has no export ${name === "default" ? "default (export default …)" : name}` +
        `${near ? `; did you mean ${near}?` : ""} ${exported.length ? `It exports ${shown}` : "It exports nothing: write export before what it shares"}`,
      part,
      from,
      line,
    );
  }
  return loaded.exports;
}

/** @internal An error's place in the script's own project: the file and line, and the line of part.js that led there. */
export interface Failure {
  message: string;
  /** Absent for part.js. */
  file?: string;
  line?: number;
}

/**
 * @internal How every runner words a failure of the script: `what` failed at
 * a line of part.js, as it always has, or at a line of another file of the
 * project with the line of part.js that called into it.
 */
export function __parcadFailure(what: string, error: unknown, entry: string): Failure {
  const located = (typeof error === "object" && error !== null ? error : {}) as { message?: unknown; stack?: string; part?: string; file?: string; line?: number };
  const message = typeof located.message === "string" ? located.message : String(error);
  let at: FileFrame | undefined;
  let calledFrom: FileFrame | undefined;
  if (error instanceof FileError || (typeof located.line === "number" && typeof located.file === "string")) {
    if (located.part === undefined) at = { part: undefined, file: located.file!, line: located.line! };
  } else {
    const frames = __parcadFrames(located.stack).filter((f) => f.part === undefined);
    at = frames[0];
    const imported = (error as { importedFrom?: FileFrame }).importedFrom;
    if (at && at.file !== ENTRY_FILE) {
      calledFrom = imported?.file === ENTRY_FILE && imported.part === undefined ? imported : [...frames].reverse().find((f) => f.file === ENTRY_FILE);
    }
  }
  if (!at) return { message: `${what}:\n${message}` };
  const source = at.file === ENTRY_FILE ? entry : runState.fileSources.get(fileKey(undefined, at.file));
  const text = source?.split("\n")[at.line - 1];
  const where = at.file === ENTRY_FILE ? `at line ${at.line}` : `at line ${at.line} of ${at.file}`;
  const quoted = text === undefined ? "" : `\n  ${at.line} | ${text.trim()}`;
  const caller = calledFrom ? `\n  called from line ${calledFrom.line} of ${ENTRY_FILE}` : "";
  return { message: `${what} ${where}:\n${message}${quoted}${caller}`, file: at.file === ENTRY_FILE ? undefined : at.file, line: at.line };
}

/** The file a project is entered by. */
const ENTRY_FILE = "part.js";

/**
 * @internal A part's source as the body `new Function` runs it in: inside a block of its
 * own, so a part's `const clearance` shadows parcad's `clearance` instead of failing to
 * parse. The block opens on a line of its own, which puts the part one line lower.
 */
export function __parcadPartBody(source: string): string {
  return `{\n${source}\n}`;
}

/** @internal Which of parcad's names a script declares with const, let or class, found by compiling it with each as a parameter. */
export function __parcadShadowedBuiltins(source: string, names: string[]): string[] {
  if (compiles(source, names) || !compiles(source)) return [];
  // Add the names back one at a time; each one that breaks the compile is a
  // name the script declares.
  const kept: string[] = [];
  const shadowed: string[] = [];
  for (const name of names) {
    if (compiles(source, [...kept, name])) kept.push(name);
    else shadowed.push(name);
  }
  return shadowed;
}

function compiles(body: string, parameters: string[] = []): boolean {
  try {
    new Function(...parameters, body);
    return true;
  } catch {
    return false;
  }
}

/**
 * @internal What a ReferenceError means when the script declares one of parcad's names: the
 * declaration hides parcad's for the whole script, above it too, so `const clearance =
 * clearance("M5")` reads its own uninitialised self. The engines say nothing of why, and QuickJS gives no line.
 */
export function __parcadShadowedBuiltinMessage(shadowed: string[], message: string): string {
  const quoted = shadowed.map((name) => `\`${name}\``);
  const list = quoted.length === 1 ? quoted[0] : `${quoted.slice(0, -1).join(", ")} and ${quoted[quoted.length - 1]}`;
  const example = shadowed[0];
  return (
    `${message}. This script declares its own ${list}, which hides parcad's for the whole script, ` +
    `above the declaration too, so a line that means parcad's \`${example}\` reads the script's before it is set. ` +
    `Give the script's another name — \`${example}Mm\`, or one saying what it holds.`
  );
}

/**
 * The keys of a returned object that are not bodies ({@link Part}); written as a statement, each is a label that does nothing.
 * Closed for bodies spread beside them: a key added later is read only beside `bodies`, or it takes a name some saved part gave a body.
 */
const PART_KEYS = ["brief", "checks", "mechanism"];

/** @internal A `checks:` the script wrote as a statement of its own, and the refusal naming the fix. */
export interface PartKeyLabel {
  from: number;
  to: number;
  message: string;
}

/**
 * @internal Every `checks:` written as a statement of the script's own, which
 * JavaScript reads as a label and runs as nothing. Proved by the engine, never
 * read off the text: a label may not repeat inside a statement it labels, so
 * the script wrapped in a block labelled `checks` compiles unless it has one of
 * its own; renaming every other `checks` says which. A script that does not
 * compile reports its own fault instead.
 */
export function __parcadLabelledPartKeys(source: string): PartKeyLabel[] {
  if (!compiles(source)) return [];
  const found: PartKeyLabel[] = [];
  for (const key of PART_KEYS) {
    const labelled = (body: string) => compiles(`${key}: {${body}\n}`);
    if (labelled(source)) continue;
    const occurrences = Array.from(source.matchAll(new RegExp(`\\b${key}\\b`, "g")), (m) => m.index);
    const allBut = (kept: number) =>
      occurrences.reduce((body, at) => (at === kept ? body : body.slice(0, at) + "_".repeat(key.length) + body.slice(at + key.length)), source);
    for (const at of occurrences) {
      if (labelled(allBut(at))) continue;
      const line = source.slice(0, at).split("\n").length;
      found.push({
        from: at,
        to: at + key.length,
        message:
          `\`${key}:\` at line ${line} is a JavaScript label, so what follows it is built and thrown away and the part has no ${key}. ` +
          `Put it in the returned object: return { bodies: { part }, ${key}: ${key === "checks" ? "[...]" : "{ ... }"} }`,
      });
    }
  }
  return found;
}

export { FileError, type LoadedFile, NO_FILES, PART_KEYS, editDistance, fileKey };
