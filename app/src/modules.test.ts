import { describe, expect, test } from "bun:test";

import * as dsl from "./dsl";
import { FileSyntaxError, readAnchors, readFile, readVariants, resolveSpecifier } from "./modules";

/** Build `files["part.js"]` with the rest of `files` beside it, as a runner does. */
function build(files: Record<string, string>) {
  const names = Object.keys(dsl);
  dsl.__parcadReadFilesWith({
    read: (_part, file) => {
      if (!(file in files)) throw new Error(`there is no ${file}`);
      return files[file];
    },
    body: (_part, file, source, isModule) => readFile(file, source, isModule).body,
  });
  dsl.__parcadReadPartsWith(undefined, dsl as Record<string, unknown>);
  dsl.__parcadTakeNotes();
  const source = files["part.js"];
  try {
    const fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", source)), undefined, "part.js");
    return { result: fn(...names.map((n) => (dsl as Record<string, unknown>)[n])) };
  } catch (e) {
    return { failure: dsl.__parcadFailure("the script threw", e, source) };
  }
}

describe("readFile", () => {
  test("every line of the rewritten file is the same line of the file", () => {
    const source = [
      "// helpers",
      "import {",
      "  a,",
      "} from \"./a.js\";",
      "export const W = 40, D = W / 2;",
      "export const [X, Y] = [1, 2];",
      "export function slab(i, { t = 3 } = {}) {",
      "  return i + t;",
      "}",
      "export default W;",
      "",
    ].join("\n");
    const read = readFile("lib.js", source, true);
    const body = read.body.split("\n");
    expect(body.slice(0, source.split("\n").length).map((line) => line.trim().startsWith("const {") || line.trim() === "" ? "" : line.trim())).toEqual(
      source.split("\n").map((line, k) => (k <= 3 ? "" : line.replace(/^export (default )?/, "").trim())).map((line, k) => (k === 9 ? "const __parcadDefaultExport = W;" : line)),
    );
    expect(read.exports.map((e) => e.name)).toEqual(["W", "D", "X", "Y", "slab", "default"]);
    expect(read.exports.find((e) => e.name === "slab")).toMatchObject({ signature: "slab(i, { t = 3 } = {})", line: 7, end: 9 });
    expect(read.exports.find((e) => e.name === "W")).toMatchObject({ signature: "W = 40", line: 5 });
    expect(read.imports).toEqual([{ specifier: "./a.js", file: "a.js", line: 2, names: [{ imported: "a", local: "a" }] }]);
  });

  test("an outline reads the comment above a declaration, or beside it", () => {
    const read = readFile(
      "lib.js",
      "/** One key's slab, in the deck plane. More detail here. */\nexport function slab(i) {}\nexport const A = 12; // deck tilt, degrees\n",
      true,
    );
    expect(read.exports.map((e) => e.doc)).toEqual(["One key's slab, in the deck plane.", "deck tilt, degrees"]);
  });

  test("part.js lists its own declarations, and exports nothing", () => {
    const read = readFile("part.js", "import { slab } from \"./lib.js\";\nfunction key(i) { return slab(i); }\nconst K = 3;\nreturn key(K);", false);
    expect(read.declarations.map((d) => d.signature)).toEqual(["key(i)", "K = 3"]);
    expect(() => readFile("part.js", "export const A = 1;\nreturn box(1, 1, 1);", false)).toThrow(/part.js is the part/);
  });

  test("a module that returns is told it is a module", () => {
    expect(() => readFile("lib.js", "export const A = 1;\nreturn A;", true)).toThrow(/lib.js is a module, which hands its names over with export/);
  });

  test("an import names a file of the project, with its .js", () => {
    const refused = (specifier: string) => {
      try {
        resolveSpecifier("bodies/key.js", specifier, 4);
      } catch (e) {
        expect(e).toBeInstanceOf(FileSyntaxError);
        expect((e as FileSyntaxError).line).toBe(4);
        return (e as Error).message;
      }
      return "accepted";
    };
    expect(resolveSpecifier("bodies/key.js", "../lib.js", 1)).toBe("lib.js");
    expect(resolveSpecifier("part.js", "./bodies/key.js", 1)).toBe("bodies/key.js");
    expect(refused("./lib")).toContain('write "./lib.js"');
    expect(refused("parcad")).toContain("in scope in every file");
    expect(refused("lodash")).toContain("importPart");
    expect(refused("../../lib.js")).toContain("outside the project's folder");
    expect(refused("../part.js")).toContain("part.js is the part itself");
  });
});

describe("running a project's files", () => {
  test("part.js builds with what its modules export, each module run once", () => {
    const built = build({
      "part.js": "import { plate } from \"./lib.js\";\nimport { W } from \"./sizes.js\";\nreturn plate(W);",
      "lib.js": "import { W, D } from \"./sizes.js\";\nexport function plate(w) {\n  return box(w, D, 3);\n}\n",
      "sizes.js": "note(\"sizes ran\", 1);\nexport const W = 40, D = 30;\n",
    });
    expect(built.failure).toBeUndefined();
    const graph = dsl.build(built.result as dsl.Part);
    expect(graph.nodes[0]).toMatchObject({ op: "cuboid", size: { x: 40, y: 30, z: 3 } });
    expect(dsl.__parcadTakeNotes().values.length).toBe(1);
  });

  test("a missing export is refused at the import, naming what is there", () => {
    const built = build({ "part.js": "// one\nimport { plat } from \"./lib.js\";\nreturn plat();", "lib.js": "export function plate() {}\n" });
    expect(built.failure?.message).toStartWith("the script threw at line 2:\n./lib.js has no export plat; did you mean plate? It exports plate");
  });

  test("two files that import each other are refused with the chain and the fix", () => {
    const built = build({
      "part.js": "import { A } from \"./a.js\";\nreturn box(A, 1, 1);",
      "a.js": "import { B } from \"./b.js\";\nexport const A = 1;\n",
      "b.js": "import { A } from \"./a.js\";\nexport const B = A + 1;\n",
    });
    expect(built.failure?.message).toContain("at line 1 of b.js");
    expect(built.failure?.message).toContain("b.js and a.js import each other (a.js → b.js → a.js)");
    expect(built.failure?.message).toContain("move what both need into a file neither imports");
  });

  test("an error in a module names the module's line and the line of part.js that called it", () => {
    const built = build({
      "part.js": "// two files\nimport { plate } from \"./lib.js\";\nreturn plate(40);",
      "lib.js": "export function plate(w) {\n  const t = undefined.t;\n  return box(w, w, t);\n}\n",
    });
    expect(built.failure?.message).toStartWith("the script threw at line 2 of lib.js:");
    expect(built.failure?.message).toContain("  2 | const t = undefined.t;");
    expect(built.failure?.message).toEndWith("called from line 3 of part.js");
    expect(built.failure?.file).toBe("lib.js");
  });

  test("a module that throws while it runs is called from its import line, not the line its bindings are hoisted to", () => {
    const built = build({
      "part.js": "// imports below\nimport { W } from \"./lib.js\";\nreturn box(W, 1, 1);",
      "lib.js": "export const W = nope.x;\n",
    });
    expect(built.failure?.message).toStartWith("the script threw at line 1 of lib.js:");
    expect(built.failure?.message).toEndWith("called from line 2 of part.js");
  });

  test("a part that only mentions export in a comment builds as it always did, sloppy syntax and all", () => {
    const built = build({ "part.js": "// export the STL once it builds\nvar package = 4;\nreturn box(package, 1, 1);" });
    expect(built.failure).toBeUndefined();
  });

  test("a module's const shadows a DSL name inside the module, as a part's does", () => {
    const built = build({
      "part.js": "import { hole } from \"./lib.js\";\nreturn box(10, 10, hole);",
      "lib.js": "export const hole = 4;\n",
    });
    expect(built.failure).toBeUndefined();
  });
});

describe("readVariants", () => {
  test("lists the names written out under partParams' variants, each at its line", () => {
    const source = [
      "export const p = partParams({ width: 80, lid: true }, {",
      "  variants: {",
      "    full: {},",
      '    "open tray": { lid: false },',
      "    [`x${1}`]: { width: 4 },",
      "    ...more,",
      "  },",
      "});",
      "other({}, { variants: { no: {} } });",
    ].join("\n");
    expect(readVariants(source)).toEqual([
      { name: "full", line: 3 },
      { name: "open tray", line: 4 },
    ]);
  });

  test("a part that declares none, and one whose set is worked out, list none", () => {
    expect(readVariants("const p = partParams({ a: 1 });")).toEqual([]);
    expect(readVariants("const p = partParams({ a: 1 }, { variants: made });")).toEqual([]);
    expect(readVariants("const = ;")).toEqual([]);
  });
});

describe("readAnchors", () => {
  test("lists each name written out in .anchor(name, frame) once, at its first line, and not a read or a computed name", () => {
    const source = [
      'const board = box(21, 51, 1).anchor("usb", frame(0, -25.5, 1));',
      'board.anchor("hole1", frame(-8, 23, 0));',
      'board.anchor("usb");',
      'for (const i of [2, 3]) board.anchor(`hole${i}`, frame());',
      "const read = (b) => b",
      '  .anchor("led", frame(0, 10, 1));',
      'board.anchor("hole1", frame());',
      "return board;",
    ].join("\n");
    expect(readAnchors(source)).toEqual([
      { name: "usb", line: 1 },
      { name: "hole1", line: 2 },
      { name: "led", line: 6 },
    ]);
  });

  test("a new expression with the same shape is no declaration, and no error", () => {
    expect(readAnchors('const s = new a.anchor("n", f);\nboard.anchor("usb", f);')).toEqual([{ name: "usb", line: 2 }]);
  });

  test("a file that does not parse names none", () => {
    expect(readAnchors("const = ;")).toEqual([]);
  });
});
