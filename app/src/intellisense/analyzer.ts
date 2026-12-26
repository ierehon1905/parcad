/**
 * A TypeScript language service that knows what a part is.
 *
 * Everything the editor offers about the language — a signature, a type, a
 * completion, an error — comes from here, and all of it is derived from
 * `dsl.ts` itself: the service compiles the DSL's own source, so a hover shows
 * the signature the kernel will actually be called with and the doc comment
 * `read_docs` serves. There is no second copy of the language to keep in step.
 *
 * Pure, and free of anything a browser supplies: the sources arrive as text and
 * the answers leave as plain data. `worker.ts` is the only thing that knows
 * this runs off the main thread, and `analyzer.test.ts` runs it in bun.
 */

import ts from "typescript";

import {
  DSL_FILE,
  GLOBALS_FILE,
  PART_FILE,
  compilerText,
  globalsFor,
  toCompiler,
  toDocument,
} from "./part-file";

export interface AnalyzerSources {
  /** `lib.*.d.ts`, keyed by bare file name. */
  libs: Record<string, string>;
  /** `dsl.ts` and what it imports, keyed by the path the importer writes. */
  modules: Record<string, string>;
  /** Every name a part is handed, which is `Object.keys(dsl)` at run time. */
  names: readonly string[];
}

/** A run of text with the kind the compiler gave it, for the editor to colour. */
export interface Span {
  text: string;
  kind: string;
}

export interface Info {
  /** The declaration, exactly as TypeScript writes it. */
  signature: Span[];
  /** The doc comment's prose, without its tags. */
  documentation: Span[];
  /** `@example`, `@param`, `@returns` — never `@remarks`; see `tagsOf`. */
  tags: { name: string; text: Span[] }[];
}

export interface CompletionItem {
  label: string;
  /** TypeScript's own kind: "method", "const", "keyword", … */
  kind: string;
  /** Where TypeScript would sort it, which the editor turns into a boost. */
  sortText: string;
  /** Set when accepting the completion is not just inserting the label. */
  insert?: string;
}

export interface SignatureInfo {
  signatures: { prefix: Span[]; params: { label: Span[]; doc: Span[] }[]; suffix: Span[] }[];
  selected: number;
  argument: number;
}

export interface Problem {
  from: number;
  to: number;
  severity: "error" | "warning";
  message: string;
}

const COMPILER_OPTIONS: ts.CompilerOptions = {
  target: ts.ScriptTarget.ES2022,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  lib: ["lib.es2022.d.ts"],
  // A part is JavaScript, and has to be read as JavaScript: `.ts` would accept
  // type annotations the runtime rejects, and the point of the diagnostics is
  // that what the editor accepts is what `new Function` accepts.
  allowJs: true,
  checkJs: true,
  // Hand-written JavaScript, not this repository's code. An unannotated
  // parameter is ordinary here, and flagging one would be noise on every part.
  strict: false,
  noImplicitAny: false,
  // Except this one, which `dsl.ts` is written under: without it a `??` whose
  // left side cannot be null keeps the right side in the type, and the DSL's
  // own source stops compiling. `agrees_with_its_own_language` holds that.
  strictNullChecks: true,
  skipLibCheck: true,
  noEmit: true,
  allowNonTsExtensions: true,
};

/** `relative` (`./lib.js`, `../params.js`) read from the folder of the file `containing`. */
function joinPath(containing: string, relative: string): string {
  const parts: string[] = [];
  for (const part of `${containing.slice(0, containing.lastIndexOf("/"))}/${relative}`.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return `/${parts.join("/")}`;
}

export function createAnalyzer(sources: AnalyzerSources) {
  const files = new Map<string, { text: string; version: number }>();
  const put = (name: string, text: string) => files.set(name, { text, version: 0 });

  for (const [name, text] of Object.entries(sources.libs)) put(`/${name}`, text);
  for (const [name, text] of Object.entries(sources.modules)) put(name, text);
  put(GLOBALS_FILE, globalsFor(sources.names));
  put(PART_FILE, compilerText(""));

  /** Each file of the project as typed, by path: part.js and the modules it imports. */
  const project = new Map<string, string>([["part.js", ""]]);
  /** Where part.js's wrapper opens, after its leading imports. */
  let partAt = 0;
  /** The file the editor shows, which every position below is an offset in. */
  let active = "part.js";
  const pathOf = (file: string) => (file === "part.js" ? PART_FILE : `/${file}`);
  /** The shown file's text, as typed. */
  let document = "";
  const activePath = () => pathOf(active);
  const mapIn = (pos: number) => (active === "part.js" ? toCompiler(pos, partAt) : pos);
  const mapOut = (pos: number) => (active === "part.js" ? toDocument(pos, document.length, partAt) : Math.min(Math.max(pos, 0), document.length));

  /** The end of part.js's leading `import` lines, which stay outside its wrapper. */
  const importsEnd = (source: string) => {
    const parsed = ts.createSourceFile(PART_FILE, source, ts.ScriptTarget.ES2022, false, ts.ScriptKind.JS);
    let end = 0;
    for (const statement of parsed.statements) {
      if (!ts.isImportDeclaration(statement)) break;
      end = statement.end;
    }
    return end;
  };

  const setFile = (name: string, source: string) => {
    project.set(name, source);
    let text = source;
    if (name === "part.js") {
      partAt = importsEnd(source);
      text = compilerText(source, partAt);
    }
    const path = pathOf(name);
    const file = files.get(path);
    if (file) {
      file.text = text;
      file.version += 1;
    } else {
      files.set(path, { text, version: 1 });
    }
    if (name === active) document = source;
  };

  const host: ts.LanguageServiceHost = {
    getScriptFileNames: () => [
      GLOBALS_FILE,
      ...Object.keys(sources.modules),
      ...[...project.keys()].map(pathOf),
    ],
    getScriptVersion: (name) => String(files.get(name)?.version ?? 0),
    getScriptSnapshot: (name) => {
      const file = files.get(name);
      return file && ts.ScriptSnapshot.fromString(file.text);
    },
    getCurrentDirectory: () => "/",
    getCompilationSettings: () => COMPILER_OPTIONS,
    getDefaultLibFileName: () => "/lib.es2022.d.ts",
    fileExists: (name) => files.has(name),
    readFile: (name) => files.get(name)?.text,
    // Every import in this program is relative and every file is in the one
    // map, so the whole of module resolution is "try the extensions".
    resolveModuleNameLiterals: (literals, containing) =>
      literals.map((literal) => {
        const base = joinPath(containing, literal.text);
        for (const extension of [".ts", ".d.ts", ".js"]) {
          const resolved = base.endsWith(extension) ? base : base + extension;
          if (files.has(resolved)) {
            return { resolvedModule: { resolvedFileName: resolved, extension } };
          }
        }
        return { resolvedModule: undefined };
      }),
  };

  const service = ts.createLanguageService(host, ts.createDocumentRegistry());

  /** The names a part must not rebind, for the diagnostic that says so. */
  const reserved = new Set(sources.names);

  return {
    /** Replace part.js. Every query below reads whatever was set last. */
    setPart(source: string) {
      setFile("part.js", source);
    },

    /** Replace one file of the project, part.js or a module beside it. */
    setFile,

    /** A module taken out of the project, or renamed away. */
    dropFile(name: string) {
      if (name === "part.js") return;
      project.delete(name);
      files.delete(pathOf(name));
    },

    /** The file the editor shows, which positions are offsets in from now on. */
    setActive(name: string) {
      active = project.has(name) ? name : "part.js";
      document = project.get(active) ?? "";
    },

    /**
     * Where the name at a position is declared in the part, and the name's own
     * span there: for ⌘-click, as in any editor. None for a name the DSL
     * declares, since the part is the only file the window has.
     */
    definition(pos: number): { at: { from: number; to: number }; target: { from: number; to: number } } | undefined {
      const found = service.getDefinitionAndBoundSpan(activePath(), mapIn(pos));
      const own = found?.definitions?.find((definition) => definition.fileName === activePath());
      if (!found || !own) return undefined;
      const span = (s: ts.TextSpan) => ({ from: mapOut(s.start), to: mapOut(s.start + s.length) });
      return { at: span(found.textSpan), target: span(own.textSpan) };
    },

    /** The signature, type and doc comment at a position, for a hover. */
    quickInfo(pos: number): (Info & { from: number; to: number }) | undefined {
      const info = service.getQuickInfoAtPosition(activePath(), mapIn(pos));
      if (!info) return undefined;
      return {
        from: mapOut(info.textSpan.start),
        to: mapOut(info.textSpan.start + info.textSpan.length),
        signature: spans(info.displayParts),
        documentation: spans(info.documentation),
        tags: tagsOf(info.tags),
      };
    },

    completions(pos: number): CompletionItem[] {
      const list = service.getCompletionsAtPosition(activePath(), mapIn(pos), {
        includeCompletionsForModuleExports: false,
        includeCompletionsWithInsertText: true,
      });
      return (list?.entries ?? [])
        // The DSL's one piece of plumbing, which the editor wraps a treatment
        // call in and a part never writes. It is bound, so rebinding it is
        // still reported below; it is just not something to offer. `docs.rs`
        // leaves the same name out of the reference, by name and for the same
        // reason — a rule rather than a list, so the two cannot drift.
        .filter((entry) => !entry.name.startsWith("__"))
        .map((entry) => ({
        label: entry.name,
        kind: entry.kind,
        sortText: entry.sortText,
        insert: entry.insertText,
      }));
    },

    /** The card for one completion, fetched only when it is highlighted. */
    completionDetail(pos: number, label: string): Info | undefined {
      const details = service.getCompletionEntryDetails(
        activePath(),
        mapIn(pos),
        label,
        undefined,
        undefined,
        undefined,
        undefined,
      );
      if (!details) return undefined;
      const documentation = spans(details.documentation);
      // A DSL name is declared as `declare const box: typeof import("./dsl").box`
      // and that declaration carries no comment of its own, so the details for
      // it come back with a signature and nothing else. A hover does not have
      // this problem — it resolves the alias — and the difference is invisible
      // unless the panel is actually looked at. So when the entry has nothing
      // to say, the module's own export is asked instead.
      const doc = documentation.length === 0 ? exported(label) : undefined;
      return {
        signature: spans(details.displayParts),
        documentation: doc ? spans(doc.documentation) : documentation,
        tags: doc ? tagsOf(doc.tags) : tagsOf(details.tags),
      };
    },

    /** Which parameter the caret is in, and what the call expects. */
    signatureHelp(pos: number): SignatureInfo | undefined {
      const help = service.getSignatureHelpItems(activePath(), mapIn(pos), undefined);
      if (!help || help.items.length === 0) return undefined;
      return {
        selected: help.selectedItemIndex,
        argument: help.argumentIndex,
        signatures: help.items.map((item) => ({
          prefix: spans(item.prefixDisplayParts),
          suffix: spans(item.suffixDisplayParts),
          params: item.parameters.map((parameter) => ({
            label: spans(parameter.displayParts),
            doc: spans(parameter.documentation),
          })),
        })),
      };
    },

    /**
     * Everything wrong with the DSL's own source, under the options above.
     *
     * Nothing shows this to a reader — it is the guard that the language the
     * editor compiles is the language the app builds. An error in `dsl.ts`
     * here costs a part the inference below it, and lands in the Problems
     * panel of whatever editor `editor_types.rs` wrote a `jsconfig.json` for.
     */
    languageProblems(): string[] {
      return Object.keys(sources.modules).flatMap((file) =>
        service
          .getSemanticDiagnostics(file)
          .map((d) => `${file}: ${ts.flattenDiagnosticMessageText(d.messageText, " ")}`),
      );
    },

    /** Everything wrong with the document, in document offsets. */
    diagnostics(): Problem[] {
      const raw = [
        ...service.getSyntacticDiagnostics(activePath()),
        ...service.getSemanticDiagnostics(activePath()),
      ];
      const problems = raw.filter(provable).map((diagnostic) => ({
        from: mapOut(diagnostic.start ?? 0),
        to: mapOut((diagnostic.start ?? 0) + (diagnostic.length ?? 0)),
        severity:
          diagnostic.category === ts.DiagnosticCategory.Warning
            ? ("warning" as const)
            : ("error" as const),
        message: ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n"),
      }));
      return active === "part.js" ? [...problems, ...rebindings()] : problems;
    },
  };

  /**
   * What `dsl.ts` says about one of its exports, read off the compiler.
   *
   * The checker rather than a second parse of the source: the doc comment a
   * completion shows is then the same text a hover shows and the same text
   * `read_docs` serves, and there is no third reading of `dsl.ts` to keep in
   * step with the other two.
   */
  function exported(name: string) {
    const program = service.getProgram();
    const file = program?.getSourceFile(DSL_FILE);
    const checker = program?.getTypeChecker();
    if (!file || !checker) return undefined;
    const module = checker.getSymbolAtLocation(file);
    if (!module) return undefined;
    const symbol = checker.getExportsOfModule(module).find((one) => one.name === name);
    if (!symbol) return undefined;
    const resolved = symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
    return {
      documentation: resolved.getDocumentationComment(checker),
      tags: resolved.getJsDocTags(checker),
    };
  }

  /**
   * Names the part declares that the DSL already holds.
   *
   * The DSL arrives as function parameters, so `const box = …` in a part is a
   * redeclaration and the script does not parse at all — the failure the
   * conventions warn about, reported where it was typed instead of as a build
   * error with no place. Only `let`, `const` and `class` conflict: `var` and
   * `function` are allowed to redeclare a parameter, and do.
   */
  function rebindings(): Problem[] {
    const file = service.getProgram()?.getSourceFile(PART_FILE);
    if (!file) return [];
    const found: Problem[] = [];
    const check = (name: ts.BindingName) => {
      if (ts.isIdentifier(name)) {
        if (!reserved.has(name.text)) return;
        found.push({
          from: toDocument(name.getStart(file), document.length, partAt),
          to: toDocument(name.getEnd(), document.length, partAt),
          severity: "error",
          message:
            `\`${name.text}\` is part of the DSL, which a part is handed as arguments, ` +
            `so this declaration would stop the script parsing. Rename it.`,
        });
        return;
      }
      if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) {
        for (const element of name.elements) if (ts.isBindingElement(element)) check(element.name);
      }
    };
    const walk = (node: ts.Node) => {
      if (ts.isVariableStatement(node)) {
        const lexical = node.declarationList.flags & (ts.NodeFlags.Let | ts.NodeFlags.Const);
        if (lexical) for (const declaration of node.declarationList.declarations) check(declaration.name);
      } else if (ts.isClassDeclaration(node) && node.name) {
        check(node.name);
      }
      ts.forEachChild(node, walk);
    };
    ts.forEachChild(file, walk);
    return found;
  }
}

export type Analyzer = ReturnType<typeof createAnalyzer>;

/**
 * Codes that mean "I could not prove the length of this array", which in a part
 * is never provable.
 *
 * A part is JavaScript, so `points.map(([x, y]) => [x, y])` is a `number[][]`
 * and there is no annotation in the file that can make it a `[number, number][]`
 * — every list of points a part computes rather than writes out lands here. The
 * elements themselves are checked: a string among the numbers, or a written-out
 * `[0, 0, 0]` where two are wanted, is a different code and still reported. See
 * docs/DEV_GOTCHAS.md, "The editor does not check the length of an array".
 */
const UNPROVABLE_LENGTH = new Set([2620, 2621]);

/** "No overload matches this call": its branches are alternatives, one per form. */
const NO_OVERLOAD_MATCHES = 2769;

/**
 * Whether a diagnostic says something a part can act on.
 *
 * A message chain is one path of explanation, so what it means is what it
 * bottoms out in — and a branch per union member means every branch has to be
 * unprovable before the whole complaint is. Overloads are the opposite: one
 * form that fails only on an unprovable length is the form the call takes.
 */
function provable(diagnostic: ts.Diagnostic): boolean {
  const unprovable = (message: string | ts.DiagnosticMessageChain): boolean => {
    if (typeof message === "string") return false;
    if (!message.next?.length) return UNPROVABLE_LENGTH.has(message.code);
    return message.code === NO_OVERLOAD_MATCHES ? message.next.some(unprovable) : message.next.every(unprovable);
  };
  return !unprovable(diagnostic.messageText);
}

function spans(parts: ts.SymbolDisplayPart[] | undefined): Span[] {
  return (parts ?? []).map((part) => ({ text: part.text, kind: part.kind }));
}

/**
 * The tags a reader of the editor wants, which are the ones `read_docs` serves
 * without `detail`.
 *
 * `@remarks` is why a rule exists, and docs/WRITING_FOR_MODELS.md keeps it out
 * of the short reply for the same reason it stays out of a tooltip: a hover is
 * read mid-keystroke, and history does not survive that.
 */
function tagsOf(tags: ts.JSDocTagInfo[] | undefined): Info["tags"] {
  return (tags ?? [])
    .filter((tag) => tag.name !== "remarks")
    .map((tag) => ({ name: tag.name, text: spans(tag.text) }));
}
