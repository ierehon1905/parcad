/**
 * One run of a part's script: its graph, and what else the window wants of it.
 *
 * Everything a run reads is in the request and everything it finds is in the
 * reply, both of them plain data, so that it runs in the page or apart from it
 * (`part-apart.ts`) with the same answer.
 */

import * as dsl from "./dsl";
import { readFile as readModule } from "./modules";

/** A saved part the script imported, as reading it last answered: its part.js and the files beside it. */
export type PartSource = { source: string; files: Record<string, string> } | { error: string };

/** A font a build asked for: the file, the imported part whose folder it is in (none for the open part's), and every character asked. */
export type FontAsked = { file: string; part: string | undefined; characters: string };
/** A font as the host last answered for the characters asked. */
export type FontSource = FontAsked & ({ table: dsl.FontTable } | { error: string });

export const fontKey = (file: string, part: string | undefined) => `${part ?? ""}\n${file}`;

export interface RunRequest {
  /** part.js as written, which failures quote. */
  source: string;
  /** The same with the editor's treatment locations written into it, which is what runs. */
  executable: string;
  /** The modules beside it, by path. */
  files: Record<string, string>;
  variant: string | undefined;
  parts: [string, PartSource][];
  fonts: FontSource[];
}

export interface RanPart {
  graph: dsl.Doc;
  treatments: dsl.TreatmentSource[];
  /** For each graph node, the script lines on its creation stack, innermost first. */
  nodeLines: number[][];
  /** What the script reported with `note()`; shown as requested, not measured. */
  notes?: { source: "from the script, not measured"; values: ReturnType<typeof dsl.__parcadTakeNotes>["values"]; dropped?: number };
  /** The variants the part declares, and which one this is. */
  variants?: dsl.DeclaredVariants;
  /** The line of the project that made each node. */
  madeAt: (dsl.FileFrame | undefined)[];
}

export type RunReply =
  | { built: RanPart; partsRead: string[]; fontsRead: FontAsked[] }
  /** Stopped at something not in the request: fetch it and run again from the top. */
  | { wantsPart: string }
  | { wantsFont: FontAsked }
  /** `file` is the module that failed, and absent for part.js. */
  | { failed: string; file?: string };

/** Each file's rewrite (`modules.ts`), by its path and text, so only the file just typed in is read again. */
const bodies = new Map<string, string>();
function moduleBody(file: string, source: string, isModule: boolean): string {
  const key = `${isModule}\0${file}\0${source}`;
  let body = bodies.get(key);
  if (body === undefined) {
    if (bodies.size > 256) bodies.clear();
    body = readModule(file, source, isModule).body;
    bodies.set(key, body);
  }
  return body;
}

/** Thrown by the reader for a part not fetched yet: not an `Error`, so no layer of the DSL wraps it. */
class PartNotLoaded {
  constructor(readonly name: string) {}
}

/** Thrown by the font reader for characters not fetched yet, as {@link PartNotLoaded} is for a part. */
class FontNotLoaded {
  constructor(readonly asked: FontAsked) {}
}

/** A failure at a line of part.js or of another file of the project, whose tab is then marked. */
class FailedAt extends Error {
  readonly file: string | undefined;
  constructor(what: string, e: unknown, source: string) {
    const failure = dsl.__parcadFailure(what, e, source);
    super(failure.message);
    this.file = failure.file;
  }
}

export function runPart(request: RunRequest): RunReply {
  const parts = new Map(request.parts);
  const fonts = new Map(request.fonts.map((font) => [fontKey(font.file, font.part), font]));
  const partsRead = new Set<string>();
  const fontsRead = new Map<string, FontAsked>();
  dsl.__parcadReadPartsWith((name) => {
    const part = parts.get(name);
    if (!part) throw new PartNotLoaded(name);
    partsRead.add(name);
    if ("error" in part) throw new Error(`importPart(${JSON.stringify(name)}): ${part.error}`);
    return part.source;
  }, { ...dsl });
  dsl.__parcadReadFilesWith({
    read: (part, file) => {
      const held = part === undefined ? request.files : (() => {
        const imported = parts.get(part);
        return imported && "files" in imported ? imported.files : {};
      })();
      if (file in held) return held[file];
      const others = Object.keys(held);
      throw new Error(`there is no ${file} in ${part ?? "this part"}${others.length ? `; its files are ${others.join(", ")}` : ""}`);
    },
    body: (_part, file, text, isModule) => moduleBody(file, text, isModule),
  });
  dsl.__parcadReadFontsWith((file, characters, part) => {
    const key = fontKey(file, part);
    const font = fonts.get(key);
    if (!font || [...characters].some((ch) => !font.characters.includes(ch))) {
      throw new FontNotLoaded({ file, part, characters: [...new Set((font?.characters ?? "") + characters)].join("") });
    }
    fontsRead.set(key, { file, part, characters: font.characters });
    if ("error" in font) throw new Error(font.error);
    return font.table;
  });
  try {
    const built = buildGraph(request);
    return { built, partsRead: [...partsRead], fontsRead: [...fontsRead.values()] };
  } catch (e) {
    if (e instanceof FontNotLoaded) return { wantsFont: e.asked };
    if (e instanceof PartNotLoaded) return { wantsPart: e.name };
    return { failed: e instanceof Error ? e.message : String(e), file: e instanceof FailedAt ? e.file : undefined };
  }
}

/**
 * Run a script and flatten what it returns.
 *
 * The DSL is injected as named parameters rather than as globals, so a script
 * cannot accidentally depend on anything the page happens to have lying around.
 */
function buildGraph({ source, executable, files, variant }: RunRequest): RanPart {
  const api = { ...dsl } as Record<string, unknown>;
  const names = Object.keys(api);

  let fn: (...args: unknown[]) => unknown;
  try {
    fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", executable)), undefined, "part.js");
  } catch (e) {
    throw new FailedAt("the script did not parse", e, source);
  }
  const [label] = dsl.__parcadLabelledPartKeys(source);
  if (label) throw new Error(label.message);

  const { graph, treatments, stacks } = dsl.__parcadRunPart(() => {
    dsl.__parcadTakeNotes();
    let result: unknown;
    try {
      result = fn(...names.map((n) => api[n]));
    } catch (e) {
      if (e instanceof PartNotLoaded || e instanceof FontNotLoaded || dsl.__parcadRunsAgain(e)) throw e;
      // A part's own `const clearance` hides parcad's above it too, which the engine's words never say.
      const shadowed = e instanceof ReferenceError ? dsl.__parcadShadowedBuiltins(source, names) : [];
      if (shadowed.length) {
        const named = new Error(dsl.__parcadShadowedBuiltinMessage(shadowed, (e as Error).message));
        named.stack = (e as Error).stack;
        throw new FailedAt("the script threw", named, source);
      }
      throw new FailedAt("the script threw", e, source);
    }
    if (!(result instanceof dsl.Shape) && (typeof result !== "object" || result === null)) {
      throw new Error(
        "the script must return a shape, or an object of named shapes for a part in several bodies.\n" +
          "End it with something like:  return body.cut(hole)   or   return { base, lid }",
      );
    }
    const treatments: dsl.TreatmentSource[] = [];
    const stacks: (string | undefined)[] = [];
    return { graph: dsl.build(result as dsl.Part, treatments, stacks), treatments, stacks };
  }, undefined, variant);
  const variants = dsl.__parcadTakeVariants();
  // The made-by marks read every file's lines, as keys of this build's files;
  // a kernel refusal names a line of whichever file made the node.
  const frames = stacks.map((stack) => dsl.__parcadFrames(stack).filter((frame) => frame.part === undefined));
  const order = ["part.js", ...Object.keys(files).sort()];
  const keyOf = (frame: dsl.FileFrame) => {
    const index = order.indexOf(frame.file);
    return index < 0 ? undefined : index * 1_000_000 + frame.line;
  };
  const nodeLines = frames.map((own) => own.map(keyOf).filter((key): key is number => key !== undefined));
  const taken = dsl.__parcadTakeNotes();
  const notes =
    taken.values.length || taken.dropped
      ? { source: "from the script, not measured" as const, values: taken.values, ...(taken.dropped && { dropped: taken.dropped }) }
      : undefined;
  return { graph, treatments, nodeLines, notes, variants, madeAt: frames.map((own) => own[0]) };
}
