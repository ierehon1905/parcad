/**
 * A project's files, read with acorn and rewritten as the function body every
 * runner already compiles a part as.
 *
 * A part is the body of a function whose parameters are the DSL
 * (`__parcadPartBody`), and so is every file of a project: its `import` lines
 * become `const` bindings to what the imported file exported, all of them on
 * the file's first line, as ES modules hoist them; its `export` keywords
 * become blanks; and a module's last line hands its exports back. Every
 * replacement keeps the line breaks it replaces, so a line of the rewritten
 * text is the same line of the file. Kept out of `dsl.ts` so the sandbox
 * loads acorn only for a script that imports something; docs/ARCHITECTURE.md,
 * "A project in several files".
 */

import { parse, type Comment } from "acorn";

/** The file every project is entered by. */
export const ENTRY = "part.js";

/** A file of a project that this one names: where, and which of its exports. */
export interface FileImport {
  /** As written, `./lib.js`. */
  specifier: string;
  /** Resolved inside the project, `lib.js` or `bodies/key.js`. */
  file: string;
  line: number;
  /** `imported` is the name exported, `default`, or `*` for the whole module. */
  names: { imported: string; local: string }[];
}

/** One name a module exports, and what a reader of its outline needs. */
export interface FileExport {
  name: string;
  kind: "function" | "class" | "const" | "let" | "var" | "default" | "from";
  line: number;
  /** The line its declaration ends on. */
  end: number;
  /** `mkSlab(i, place)`, `H0 = 9.5`, or the bare name when its value is long. */
  signature: string;
  /** The first sentence of the comment above it, or beside it on its line. */
  doc?: string;
}

/** A file as it runs, and what its `import` and `export` lines say. */
export interface ReadFile {
  /** The function body: every line where the file has it. */
  body: string;
  imports: FileImport[];
  exports: FileExport[];
  /** Files whose every export this one passes on (`export * from`). */
  star: string[];
  /** The entry's own top-level functions and constants, the way a module's exports are listed. */
  declarations: FileExport[];
}

/** Source this reader refuses, at a line of its file. */
export class FileSyntaxError extends SyntaxError {
  constructor(
    message: string,
    readonly file: string,
    readonly line: number,
  ) {
    super(message);
  }
}

/** Whether `source` has a word that could be an `import` or `export`: the cheap test before acorn is loaded at all. */
export function mayUseModules(source: string): boolean {
  return /(?:^|[^.\w$])(?:import|export)(?![\w$])/.test(source);
}

const FILE_SEGMENT = /^[A-Za-z0-9_][\w.-]*$/;

/**
 * The project file `specifier` names from `from`, or a refusal that says what
 * to write instead. Paths are relative and carry `.js`, as ES modules in a
 * browser need; a bare name is never a file here.
 */
export function resolveSpecifier(from: string, specifier: string, line: number): string {
  const refuse = (why: string): never => {
    throw new FileSyntaxError(`import ${JSON.stringify(specifier)}: ${why}`, from, line);
  };
  if (specifier === "parcad" || specifier.startsWith("parcad/") || specifier.startsWith("@parcad")) {
    refuse("parcad's own names (box, cylinder, importPart, …) are in scope in every file, with no import");
  }
  if (!specifier.startsWith("./") && !specifier.startsWith("../")) {
    refuse('an import names a file of this project, like "./lib.js"; a saved part\'s shapes come from importPart("name")');
  }
  if (!specifier.endsWith(".js")) refuse(`write ${JSON.stringify(`${specifier.replace(/\.(ts|mjs|cjs)$/, "")}.js`)}, with the file's .js`);
  const path = from.split("/").slice(0, -1);
  for (const segment of specifier.split("/")) {
    if (segment === "." || segment === "") continue;
    if (segment === "..") {
      if (!path.length) refuse("that is outside the project's folder; a file imports only files of its own project");
      path.pop();
    } else if (!FILE_SEGMENT.test(segment)) {
      refuse(`${JSON.stringify(segment)} is not a file name here: letters, digits, _ . and -, not starting with a dot`);
    } else {
      path.push(segment);
    }
  }
  const file = path.join("/");
  if (file === ENTRY) refuse(`${ENTRY} is the part itself, which returns what it builds; import the module it uses instead`);
  return file;
}

/** The binding a default export with no name of its own is kept in. */
const DEFAULT_BINDING = "__parcadDefaultExport";

type Node = { type: string; start: number; end: number; loc?: { start: { line: number; column: number } }; [key: string]: any };

/**
 * Read `file` of a project and rewrite it as the body it runs as. `isModule`
 * is false for the entry, `part.js`, which may import but ends in `return`
 * and exports nothing. Throws {@link FileSyntaxError}, at its line.
 */
export function readFile(file: string, source: string, isModule: boolean): ReadFile {
  const comments: Comment[] = [];
  let program: Node;
  try {
    program = parse(source, {
      ecmaVersion: "latest",
      sourceType: "module",
      allowReturnOutsideFunction: !isModule,
      allowHashBang: true,
      locations: true,
      onComment: comments,
    }) as unknown as Node;
  } catch (e) {
    const error = e as SyntaxError & { loc?: { line: number } };
    const message = error.message.replace(/ \(\d+:\d+\)$/, "");
    const line = error.loc?.line ?? 1;
    const hint =
      isModule && /'return' outside of function/.test(message)
        ? `; ${file} is a module, which hands its names over with export, and only ${ENTRY} returns what it builds`
        : "";
    throw new FileSyntaxError(`${message}${hint}`, file, line);
  }

  const read: ReadFile = { body: "", imports: [], exports: [], star: [], declarations: [] };
  const edits: { from: number; to: number; text: string }[] = [];
  const hoisted: string[] = [];
  const exported: string[] = [];
  const lineOf = (node: Node) => node.loc?.start.line ?? 1;
  const endOf = (node: Node) => (node.loc as { end?: { line: number } } | undefined)?.end?.line ?? lineOf(node);
  const blank = (from: number, to: number) =>
    edits.push({ from, to, text: source.slice(from, to).replace(/[^\n\r\u2028\u2029]/g, " ") });
  const nameOf = (node: Node) => (node.type === "Identifier" ? (node.name as string) : String(node.value));
  const call = (target: string, names: string[] | null, line: number) =>
    `__parcadImport(${JSON.stringify(file)}, ${JSON.stringify(target)}, ${names ? JSON.stringify(names) : "null"}, ${line})`;
  const noExport = (node: Node): never => {
    throw new FileSyntaxError(
      `${ENTRY} is the part, which returns what it builds and exports nothing; put what other files share in a module beside it, like lib.js, and import it here`,
      file,
      lineOf(node),
    );
  };

  let reexports = 0;
  for (const node of program.body as Node[]) {
    const line = lineOf(node);
    if (node.type === "ImportDeclaration") {
      if (node.attributes?.length) {
        throw new FileSyntaxError("import attributes (with { … }) are not read here: import a .js file of the project", file, line);
      }
      const target = resolveSpecifier(file, node.source.value, line);
      const names = (node.specifiers as Node[]).map((s) => ({
        imported: s.type === "ImportDefaultSpecifier" ? "default" : s.type === "ImportNamespaceSpecifier" ? "*" : nameOf(s.imported),
        local: s.local.name as string,
      }));
      read.imports.push({ specifier: node.source.value, file: target, line, names });
      const whole = names.find((n) => n.imported === "*");
      const named = names.filter((n) => n.imported !== "*");
      if (named.length) {
        const pattern = named.map((n) => `${JSON.stringify(n.imported)}: ${n.local}`).join(", ");
        hoisted.push(`const { ${pattern} } = ${call(target, named.map((n) => n.imported), line)};`);
      }
      if (whole) hoisted.push(`const ${whole.local} = ${call(target, null, line)};`);
      if (!names.length) hoisted.push(`${call(target, [], line)};`);
      blank(node.start, node.end);
      continue;
    }
    if (node.type === "ExportAllDeclaration" || (node.type === "ExportNamedDeclaration" && node.source)) {
      if (!isModule) noExport(node);
      const target = resolveSpecifier(file, node.source.value, line);
      const binding = `__parcadReexport${reexports++}`;
      if (node.type === "ExportAllDeclaration") {
        hoisted.push(`const ${binding} = ${call(target, null, line)};`);
        read.imports.push({ specifier: node.source.value, file: target, line, names: [{ imported: "*", local: binding }] });
        if (node.exported) {
          const name = nameOf(node.exported);
          exported.push(`${JSON.stringify(name)}: ${binding}`);
          read.exports.push({ name, kind: "from", line, end: endOf(node), signature: `${name}: * from ${JSON.stringify(node.source.value)}` });
        } else {
          exported.unshift(`...__parcadStarExports(${binding})`);
          read.star.push(target);
        }
      } else {
        const pairs = (node.specifiers as Node[]).map((s) => ({ imported: nameOf(s.local), name: nameOf(s.exported) }));
        hoisted.push(`const ${binding} = ${call(target, pairs.map((p) => p.imported), line)};`);
        read.imports.push({
          specifier: node.source.value,
          file: target,
          line,
          names: pairs.map((p) => ({ imported: p.imported, local: binding })),
        });
        for (const p of pairs) {
          exported.push(`${JSON.stringify(p.name)}: ${binding}[${JSON.stringify(p.imported)}]`);
          read.exports.push({ name: p.name, kind: "from", line, end: endOf(node), signature: `${p.name} from ${JSON.stringify(node.source.value)}` });
        }
      }
      blank(node.start, node.end);
      continue;
    }
    if (node.type === "ExportNamedDeclaration") {
      if (!isModule) noExport(node);
      const declaration = node.declaration as Node | null;
      if (!declaration) {
        for (const s of node.specifiers as Node[]) {
          const local = nameOf(s.local);
          const name = nameOf(s.exported);
          exported.push(`${JSON.stringify(name)}: ${local}`);
          read.exports.push({ name, kind: "const", line, end: endOf(node), signature: name === local ? name : `${name} (${local})` });
        }
        blank(node.start, node.end);
        continue;
      }
      blank(node.start, declaration.start);
      const doc = docAbove(source, comments, node);
      if (declaration.type === "FunctionDeclaration" || declaration.type === "ClassDeclaration") {
        const name = declaration.id.name as string;
        exported.push(`${JSON.stringify(name)}: ${name}`);
        const kind = declaration.type === "FunctionDeclaration" ? "function" : "class";
        read.exports.push({
          name,
          kind,
          line,
          end: endOf(node),
          signature: kind === "function" ? `${name}${parameters(source, declaration)}` : `class ${name}`,
          doc,
        });
        continue;
      }
      for (const declarator of declaration.declarations as Node[]) {
        for (const name of bound(declarator.id)) {
          exported.push(`${JSON.stringify(name)}: ${name}`);
          const single = declarator.id.type === "Identifier";
          read.exports.push({
            name,
            kind: declaration.kind,
            line: lineOf(declarator),
            end: endOf(declarator),
            signature: single ? valueSignature(source, name, declarator.init) : name,
            doc: doc ?? docBeside(source, comments, declaration),
          });
        }
      }
      continue;
    }
    if (node.type === "ExportDefaultDeclaration") {
      if (!isModule) noExport(node);
      const declaration = node.declaration as Node;
      const named = (declaration.type === "FunctionDeclaration" || declaration.type === "ClassDeclaration") && declaration.id;
      const doc = docAbove(source, comments, node);
      if (named) {
        blank(node.start, declaration.start);
        exported.push(`"default": ${declaration.id.name}`);
        const signature =
          declaration.type === "FunctionDeclaration"
            ? `default ${declaration.id.name}${parameters(source, declaration)}`
            : `default class ${declaration.id.name}`;
        read.exports.push({ name: "default", kind: "default", line, end: endOf(node), signature, doc });
      } else {
        edits.push({ from: node.start, to: declaration.start, text: `const ${DEFAULT_BINDING} = ` });
        if (source[node.end - 1] !== ";") edits.push({ from: node.end, to: node.end, text: ";" });
        exported.push(`"default": ${DEFAULT_BINDING}`);
        read.exports.push({ name: "default", kind: "default", line, end: endOf(node), signature: valueSignature(source, "default", declaration), doc });
      }
      continue;
    }
    if (!isModule) listDeclared(read.declarations, source, comments, node, lineOf, endOf);
  }

  edits.sort((a, b) => a.from - b.from);
  let body = hoisted.length ? `${hoisted.join(" ")} ` : "";
  let at = 0;
  for (const edit of edits) {
    body += source.slice(at, edit.from) + edit.text;
    at = edit.to;
  }
  body += source.slice(at);
  if (isModule) body += `\nreturn __parcadModuleExports({ ${exported.join(", ")} });`;
  read.body = body;
  return read;
}

/** An anchor a file declares with a name written out: `.anchor("usb", frame)`, and its line. */
export interface AnchorDeclared {
  name: string;
  line: number;
}

/**
 * The anchors `source` declares by a literal name, `.anchor("usb", frame)`, each
 * name once at its first line, for the outline: read without running the file,
 * so a name built in a loop is not among them. Empty for a file acorn refuses.
 */
export function readAnchors(source: string): AnchorDeclared[] {
  const found = new Map<string, number>();
  eachCall(source, (n) => {
    const [name, frame] = n.arguments as Node[];
    if (
      n.callee?.type === "MemberExpression" &&
      !n.callee.computed &&
      n.callee.property?.name === "anchor" &&
      n.arguments.length === 2 &&
      name.type === "Literal" &&
      typeof name.value === "string" &&
      frame.type !== "SpreadElement" &&
      !found.has(name.value)
    ) {
      found.set(name.value, n.callee.property.loc?.start.line ?? 1);
    }
  });
  return [...found].map(([name, line]) => ({ name, line }));
}

/**
 * The variants `source` declares with their names written out,
 * `partParams(…, { variants: { small: { … } } })`, each at its line: read
 * without running the file, so names a script works out are not among them.
 */
export function readVariants(source: string): VariantDeclared[] {
  const found: VariantDeclared[] = [];
  eachCall(source, (n) => {
    const rules = n.arguments[1] as Node | undefined;
    if (n.callee?.name !== "partParams" || rules?.type !== "ObjectExpression") return;
    for (const variant of propertyOf(rules, "variants")?.properties ?? []) {
      const name = variant.type === "Property" && !variant.computed ? (variant.key.name ?? variant.key.value) : undefined;
      if (name !== undefined) found.push({ name: String(name), line: variant.loc?.start.line ?? 1 });
    }
  });
  return found;
}

/** A variant a file declares with its name written out, and its line. */
export interface VariantDeclared {
  name: string;
  line: number;
}

/** The object written as `key` in the object literal `node`. */
function propertyOf(node: Node, key: string): Node | undefined {
  const property = (node.properties as Node[]).find((p) => p.type === "Property" && !p.computed && (p.key.name ?? p.key.value) === key);
  return property?.value?.type === "ObjectExpression" ? property.value : undefined;
}

/** Every call written in `source`; none for a file acorn refuses. */
function eachCall(source: string, call: (node: Node) => void): void {
  let program: Node;
  try {
    program = parse(source, { ecmaVersion: "latest", sourceType: "module", allowReturnOutsideFunction: true, allowHashBang: true, locations: true }) as unknown as Node;
  } catch {
    return;
  }
  const visit = (node: unknown): void => {
    if (Array.isArray(node)) return node.forEach(visit);
    if (!node || typeof node !== "object" || typeof (node as Node).type !== "string") return;
    const n = node as Node;
    if (n.type === "CallExpression") call(n);
    for (const key of Object.keys(n)) if (key !== "loc") visit(n[key]);
  };
  visit(program);
}

/** The entry's own top-level function or constant, listed the way a module's exports are. */
function listDeclared(
  into: FileExport[],
  source: string,
  comments: Comment[],
  node: Node,
  lineOf: (node: Node) => number,
  endOf: (node: Node) => number,
): void {
  if (node.type === "FunctionDeclaration" || node.type === "ClassDeclaration") {
    const name = node.id.name as string;
    const kind = node.type === "FunctionDeclaration" ? "function" : "class";
    const signature = kind === "function" ? `${name}${parameters(source, node)}` : `class ${name}`;
    into.push({ name, kind, line: lineOf(node), end: endOf(node), signature, doc: docAbove(source, comments, node) });
    return;
  }
  if (node.type !== "VariableDeclaration") return;
  const doc = docAbove(source, comments, node);
  for (const declarator of node.declarations as Node[]) {
    for (const name of bound(declarator.id)) {
      into.push({
        name,
        kind: node.kind,
        line: lineOf(declarator),
        end: endOf(declarator),
        signature: declarator.id.type === "Identifier" ? valueSignature(source, name, declarator.init) : name,
        doc: doc ?? docBeside(source, comments, node),
      });
    }
  }
}

/** Every name a binding pattern declares. */
function bound(pattern: Node | null): string[] {
  if (!pattern) return [];
  switch (pattern.type) {
    case "Identifier":
      return [pattern.name as string];
    case "ArrayPattern":
      return (pattern.elements as (Node | null)[]).flatMap(bound);
    case "ObjectPattern":
      return (pattern.properties as Node[]).flatMap((p) => bound(p.type === "RestElement" ? p.argument : p.value));
    case "AssignmentPattern":
      return bound(pattern.left);
    case "RestElement":
      return bound(pattern.argument);
    default:
      return [];
  }
}

const squeeze = (text: string) => text.replace(/\s+/g, " ").trim();

/** A function's parameter list as written, `(i, place)`, cut where it runs long. */
function parameters(source: string, fn: Node): string {
  const params = fn.params as Node[];
  if (!params.length) return "()";
  const text = squeeze(source.slice(params[0].start, params[params.length - 1].end));
  return `(${text.length > 80 ? `${text.slice(0, 77)}…` : text})`;
}

/** `name(params)` for a function value, `name = value` for a short one, the bare name otherwise. */
function valueSignature(source: string, name: string, value: Node | null | undefined): string {
  if (!value) return name;
  if (value.type === "ArrowFunctionExpression" || value.type === "FunctionExpression") return `${name}${parameters(source, value)}`;
  const text = squeeze(source.slice(value.start, value.end));
  return text.length <= 40 ? `${name} = ${text}` : name;
}

/** The first sentence of a comment, without its markers or a banner's rule. */
function sentence(text: string): string | undefined {
  const plain = squeeze(text.replace(/^\s*\*+/gm, " ").replace(/[=\-*#~_]{3,}/g, " ").replace(/@\w+[\s\S]*/, ""));
  if (!plain) return undefined;
  const end = plain.search(/[.!?](\s|$)/);
  const first = end >= 0 ? plain.slice(0, end + 1) : plain;
  return first.length > 100 ? `${first.slice(0, 97)}…` : first;
}

type Located = Comment & { loc?: { start: { line: number }; end: { line: number } } };

/** The comment that ends on the line above `node`: a block comment, or a run of line comments. */
function docAbove(source: string, comments: Comment[], node: Node): string | undefined {
  let line = (node.loc?.start.line ?? 1) - 1;
  const run: string[] = [];
  for (let k = comments.length - 1; k >= 0; k--) {
    const comment = comments[k] as Located;
    if (comment.end > node.start) continue;
    if ((comment.loc?.end.line ?? 0) !== line) break;
    // A comment after code on its line belongs to that code, not to what follows.
    const lineStart = source.lastIndexOf("\n", comment.start - 1) + 1;
    if (/\S/.test(source.slice(lineStart, comment.start))) break;
    // Only space between the comment and what it documents.
    if (/\S/.test(source.slice(comment.end, run.length ? (comments[k + 1] as Located).start : node.start))) break;
    run.unshift(comment.value);
    if (comment.type === "Block") break;
    line = (comment.loc?.start.line ?? 0) - 1;
  }
  return run.length ? sentence(run.join(" ")) : undefined;
}

/** A line comment after `node` on its last line: the way a parameter's unit and meaning are often written. */
function docBeside(source: string, comments: Comment[], node: Node): string | undefined {
  const lineEnd = source.indexOf("\n", node.end);
  const until = lineEnd < 0 ? source.length : lineEnd;
  const comment = comments.find((c) => c.start >= node.end && c.start < until && c.type === "Line");
  return comment ? sentence(comment.value) : undefined;
}

/** Lines `from` to `to` of `text`, numbered, as a reader of part of a file quotes them back. */
export function numbered(text: string, from: number, to: number): string {
  const lines = text.split("\n").slice(from - 1, to);
  const width = String(from + lines.length - 1).length;
  return lines.map((line, k) => `${String(from + k).padStart(width)}  ${line}`).join("\n");
}
