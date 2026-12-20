/**
 * What the editor is allowed to say about a part.
 *
 * Two questions, and the second is the one that makes this worth running. The
 * first — does a real mistake get reported — is easy and every checker passes
 * it. The second is whether *correct* parts come out clean, and a type checker
 * aimed at hand-written JavaScript fails that one by default: the seed corpus
 * produced ten complaints before `UNPROVABLE_LENGTH`, every one of them about
 * an array literal whose length TypeScript cannot prove and a part cannot
 * annotate. A checker that cries wolf on the shipped examples is worse than no
 * checker, so the corpus is the gate.
 */

import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";

import * as dsl from "../dsl";
import { createAnalyzer, type AnalyzerSources } from "./analyzer";
import { globalsFor, toCompiler, toDocument } from "./part-file";

const root = resolve(import.meta.dir, "../../..");
const libDir = resolve(root, "app/node_modules/typescript/lib");
const dslDir = resolve(root, "app/src/dsl");
const dslSubmodules: Record<string, string> = existsSync(dslDir)
  ? Object.fromEntries(
      readdirSync(dslDir)
        .filter((name) => name.endsWith(".ts") && !name.endsWith(".test.ts"))
        .map((name) => [`/dsl/${name}`, readFileSync(resolve(dslDir, name), "utf8")]),
    )
  : {};

const sources: AnalyzerSources = {
  libs: Object.fromEntries(
    readdirSync(libDir)
      .filter((name) => /^lib\.(es|decorators)[\w.]*\.d\.ts$/.test(name) && !name.includes(".full."))
      .map((name) => [name, readFileSync(resolve(libDir, name), "utf8")]),
  ),
  modules: {
    "/dsl.ts": readFileSync(resolve(root, "app/src/dsl.ts"), "utf8"),
    ...dslSubmodules,
    "/selectors.ts": readFileSync(resolve(root, "app/src/selectors.ts"), "utf8"),
    "/glyphs.ts": readFileSync(resolve(root, "app/src/glyphs.ts"), "utf8"),
    "/svg-file.ts": readFileSync(resolve(root, "app/src/svg-file.ts"), "utf8"),
    "/svg-regions.ts": readFileSync(resolve(root, "app/src/svg-regions.ts"), "utf8"),
  },
  names: Object.keys(dsl),
};

const analyzer = createAnalyzer(sources);
const problemsFor = (source: string) => {
  analyzer.setPart(source);
  return analyzer.diagnostics();
};

describe("a part with variants", () => {
  const rules = `{ variants: { small: { width: 50 } }, refuse: (q) => q.width < 30 && "make width 30 or more" }`;
  const part = (use: string) => `const p = partParams({ width: 80, screws: (q) => (q.width > 60 ? 4 : 2) }, ${rules});\n${use}`;

  test("reads a derived parameter as the value its function returns", () => {
    expect(problemsFor(part("return box(p.width, 10, p.screws);"))).toEqual([]);
    expect(problemsFor(part("return box(p.width, 10, p.screws.length);"))[0]?.message).toContain("length");
  });

  test("keeps the parameters no variant names", () => {
    const own = "const p = partParams({ a: 1, b: 2, c: true }, { variants: { x: { a: 3 }, y: { c: false } } });\nreturn box(p.a, p.b, p.c ? 1 : 2);";
    expect(problemsFor(own)).toEqual([]);
  });

  test("marks a variant that overrides a parameter the part does not take", () => {
    expect(problemsFor(part("return box(p.width, 10, 1);").replace("{ width: 50 }", "{ widht: 50 }"))[0]?.message).toContain("widht");
  });
});

describe("the language the editor compiles", () => {
  test("has nothing wrong with it under the editor's own options", () => {
    // `dsl.ts` is written under `strict`, and the editor reads parts under a
    // looser setting so that hand-written JavaScript is not hammered. Where
    // the two disagree the DSL stops compiling and every part below it loses
    // its types — which is how `strictNullChecks` came to be on: without it a
    // `??` whose left side cannot be null keeps the right side in the type.
    expect(analyzer.languageProblems()).toEqual([]);
    // The first call type-checks all of dsl.ts cold: about 1 s alone, past bun's 5 s under the pre-push gate's three lanes.
  }, 30_000);
});

describe("the seed parts", () => {
  const examples = readdirSync(resolve(root, "examples")).filter((name) => name.endsWith(".js"));

  test("there are some", () => {
    expect(examples.length).toBeGreaterThan(20);
  });

  for (const name of examples) {
    test(`${name} has nothing wrong with it`, () => {
      const problems = problemsFor(readFileSync(resolve(root, "examples", name), "utf8"));
      expect(problems.map((problem) => problem.message)).toEqual([]);
    });
  }
});

describe("a mistake is still reported", () => {
  const cases: [string, string, string][] = [
    ["a misspelt method", "return box(1, 2, 3).edges('>Z').filet(2);", "fillet"],
    ["a missing argument", "return cylinder(3);", "Expected 2 arguments"],
    ["an option that does not exist", "return box(1,2,3).edges('>Z').fillet(2, { radiuss: 1 });", "radiuss"],
    ["a string where a number goes", "return box(10, 'wide', 30);", "not assignable"],
    ["a name that does not exist", "return boxx(1, 2, 3);", "Cannot find name"],
    ["a type annotation, which a part cannot have", "const t: number = 3;\nreturn box(t, t, t);", "TypeScript files"],
    ["a literal of the wrong length", "return extrude([[0,0],[1,1,1],[2,2]], 5);", "not assignable"],
  ];
  for (const [what, source, says] of cases) {
    test(what, () => {
      const problems = problemsFor(source);
      expect(problems.length).toBeGreaterThan(0);
      expect(problems.map((problem) => problem.message).join("\n")).toContain(says);
    });
  }
});

describe("a length TypeScript cannot prove is not a mistake", () => {
  test("points computed by a map", () => {
    expect(problemsFor("const p = [1,2,3].map((i) => [i, i * 2]);\nreturn extrude(p, 5);")).toEqual([]);
  });
  test("a path computed by a map", () => {
    expect(problemsFor("const p = [1,2].map((i) => [i, 0, i]);\nreturn pipe(p, 2);")).toEqual([]);
  });
});

describe("a part may not rebind the DSL", () => {
  test("const, which stops the script parsing", () => {
    const problems = problemsFor("const box = 3;\nreturn cylinder(1, 2);");
    expect(problems.some((problem) => problem.message.includes("part of the DSL"))).toBe(true);
  });

  test("the same by destructuring", () => {
    const problems = problemsFor("const { hull } = {};\nreturn cylinder(1, 2);");
    expect(problems.some((problem) => problem.message.includes("part of the DSL"))).toBe(true);
  });

  test("but var and function may, because JavaScript lets them", () => {
    // `new Function("box", "var box = 3")` is legal; `const` is not. The editor
    // has to draw that line where the runtime draws it.
    expect(new Function("box", "var box = 3; return box;")(1)).toBe(3);
    const problems = problemsFor("var box = 3;\nreturn cylinder(1, 2);");
    expect(problems.some((problem) => problem.message.includes("part of the DSL"))).toBe(false);
  });
});

describe("what a hover says", () => {
  const source = 'const plate = box(80, 60, 8);\nreturn plate.edges(">Z").fillet(2);\n';

  test("a function carries its signature, its prose and its example", () => {
    analyzer.setPart('return holeFor("M5", 6);');
    const info = analyzer.quickInfo(8)!;
    expect(info.signature.map((span) => span.text).join("")).toContain("thread: string");
    expect(info.documentation.map((span) => span.text).join("")).toContain("named fastener");
    expect(info.tags.map((tag) => tag.name)).toContain("example");
  });

  test("never the remarks, which are why rather than how", () => {
    analyzer.setPart('return holeFor("M5", 6);');
    expect(analyzer.quickInfo(8)!.tags.map((tag) => tag.name)).not.toContain("remarks");
  });

  test("the span it reports is the name under the pointer", () => {
    analyzer.setPart(source);
    const info = analyzer.quickInfo(source.indexOf("box(") + 1)!;
    expect(source.slice(info.from, info.to)).toBe("box");
  });

  test("a link in a doc comment reads as the name, not as its markup", () => {
    const source = "const p = box(1, 2, 3);\nreturn p.at(1, 2, 3);";
    analyzer.setPart(source);
    const info = analyzer.quickInfo(source.indexOf(".at(") + 2)!;
    // TypeScript returns `{@link `, `translate`, `}` as three parts; the braces
    // are markup and only the name is prose.
    expect(info.documentation.filter((span) => span.kind === "link").length).toBe(2);
    expect(info.documentation.some((span) => span.kind === "linkName")).toBe(true);
  });

  test("a constant carries its type", () => {
    analyzer.setPart(source);
    const info = analyzer.quickInfo(source.indexOf("plate.edges") + 2)!;
    expect(info.signature.map((span) => span.text).join("")).toBe("const plate: Shape");
  });
});

describe("what a completion offers", () => {
  test("the DSL, by name", () => {
    analyzer.setPart("const a = cyl");
    const labels = analyzer.completions(13).map((entry) => entry.label);
    expect(labels).toContain("cylinder");
  });

  test("never the DSL's own plumbing", () => {
    // TypeScript answers with everything in scope and the editor narrows it to
    // what was typed, so the only place this can be kept out is here.
    analyzer.setPart("const a = __");
    const labels = analyzer.completions(12).map((entry) => entry.label);
    expect(labels).not.toContain("__parcadTreatmentSource");
    expect(labels).toContain("around");
  });

  test("the methods of what the expression is", () => {
    const source = "const plate = box(1, 2, 3);\nplate.";
    analyzer.setPart(source);
    const labels = analyzer.completions(source.length).map((entry) => entry.label);
    expect(labels).toContain("fillet");
    expect(labels).toContain("edges");
    expect(labels).not.toContain("cylinder");
  });
});

describe("what the panel beside a completion says", () => {
  // The panel was a signature and nothing else for three commits, because a
  // DSL name is declared as an alias with no comment of its own and only a
  // hover resolves the alias. A check that reads the reply cannot see that a
  // panel is empty on screen; a check that reads the reply's documentation can.
  test("a DSL name carries the same prose and example as its hover", () => {
    analyzer.setPart("const q = hole");
    const detail = analyzer.completionDetail(14, "holeFor")!;
    expect(detail.documentation.map((span) => span.text).join("")).toContain("named fastener");
    expect(detail.tags.map((tag) => tag.name)).toContain("example");
  });

  test("and so does a method", () => {
    const source = "const p = box(1, 2, 3);\np.";
    analyzer.setPart(source);
    const detail = analyzer.completionDetail(source.length, "fillet")!;
    expect(detail.documentation.map((span) => span.text).join("")).toContain("Round the edges");
  });
});

describe("which argument is being typed", () => {
  test("the second, after the comma", () => {
    const source = 'return holeFor("M5", ';
    analyzer.setPart(source);
    const help = analyzer.signatureHelp(source.length)!;
    expect(help.argument).toBe(1);
    expect(help.signatures[0].params[1].label.map((span) => span.text).join("")).toContain("depth");
  });
});

describe("the wrapper the compiler needs", () => {
  test("is invisible to every offset that crosses it", () => {
    expect(toDocument(toCompiler(17), 100)).toBe(17);
    expect(toDocument(0, 100)).toBe(0);
    expect(toDocument(10_000, 40)).toBe(40);
  });

  test("declares exactly the names the runtime binds", () => {
    const declared = globalsFor(Object.keys(dsl))
      .split("\n")
      .map((line) => line.replace(/^declare const (\w+).*$/, "$1"));
    expect(declared).toEqual(Object.keys(dsl));
  });
});

describe("definition", () => {
  test("a name the part declares leads to its declaration", () => {
    const source = "const W = 72;\nconst plate = box(W, 10, 2);\nreturn plate;";
    analyzer.setPart(source);
    const use = source.indexOf("W,");
    expect(analyzer.definition(use)).toEqual({ at: { from: use, to: use + 1 }, target: { from: 6, to: 7 } });
    const returned = source.lastIndexOf("plate");
    expect(analyzer.definition(returned)?.target).toEqual({ from: source.indexOf("plate"), to: source.indexOf("plate") + 5 });
  });

  test("a name the DSL declares has nowhere in the part to go", () => {
    analyzer.setPart("return box(1, 1, 1);");
    expect(analyzer.definition(8)).toBeUndefined();
  });
});

describe("a part in several files", () => {
  const lib = "/** A plate with a hole through its middle. */\nexport function plate(w, d) {\n  return box(w, d, 3);\n}\nexport const W = 40;\n";

  test("part.js imports a module beside it, and reads its exports' types", () => {
    const fresh = createAnalyzer(sources);
    fresh.setFile("lib.js", lib);
    const part = 'import { plate, W } from "./lib.js";\nreturn plate(W, 30);';
    fresh.setPart(part);
    fresh.setActive("part.js");
    expect(fresh.diagnostics()).toEqual([]);
    const at = part.indexOf("W, 30");
    expect(fresh.quickInfo(at)?.signature.map((s) => s.text).join("")).toContain("const W: 40");
  }, 30_000);

  test("a name the module does not export is marked where the import writes it", () => {
    const fresh = createAnalyzer(sources);
    fresh.setFile("lib.js", lib);
    const part = 'import { plat } from "./lib.js";\nreturn box(1, 1, 1);';
    fresh.setPart(part);
    fresh.setActive("part.js");
    const [problem] = fresh.diagnostics();
    expect(part.slice(problem.from, problem.to)).toBe("plat");
    expect(problem.message).toContain("plat");
  }, 30_000);

  test("a module is checked as the file it is, with the DSL in scope", () => {
    const fresh = createAnalyzer(sources);
    fresh.setFile("lib.js", lib.replace("box(w, d, 3)", "box(w, d, nope)"));
    fresh.setActive("lib.js");
    const problems = fresh.diagnostics();
    expect(problems.map((p) => p.message).join("\n")).toContain("nope");
    expect(problems.every((p) => p.message.includes("nope"))).toBe(true);
  }, 30_000);
});

describe("a module in a folder", () => {
  test("imports a file above it with ../", () => {
    const fresh = createAnalyzer(sources);
    fresh.setFile("params.js", "export const WALL = 2;\n");
    fresh.setFile("bodies/base.js", 'import { WALL } from "../params.js";\nexport const plate = () => box(10, 10, WALL);\n');
    fresh.setActive("bodies/base.js");
    expect(fresh.diagnostics()).toEqual([]);
  }, 30_000);
});

describe("a frame's way back, in the editor", () => {
  test("toLocal, toWorld and reach are offered on a frame", () => {
    const source = 'const deck = frame(0, 0, 20).tilt(12, "-y");\ndeck.';
    analyzer.setPart(source);
    const labels = analyzer.completions(source.length).map((entry) => entry.label);
    for (const name of ["toLocal", "toWorld", "reach"]) expect(labels).toContain(name);
  });

  test("a point comes back as a point, and a frame as numbers toWorld turns back", () => {
    const source = [
      'const deck = frame(0, 0, 20).tilt(12, "-y");',
      "const [u, v, w] = deck.toLocal([10, -5, 33]);",
      "const seat = deck.toLocal(box(1, 2, 3).frame());",
      'const line = deck.reach("y", { z: 40 });',
      "return box(1, 1, w).in(deck.toWorld(seat)).in(line).at(u, v, deck.toWorld([0, 0, 1])[2]);",
    ].join("\n");
    expect(problemsFor(source).map((problem) => problem.message)).toEqual([]);
  });

  test("a point kept in a const, whose length the editor cannot prove, is no error", () => {
    // `const p = [10, -5, 33]` is a number[]: the point form fails only on its length,
    // which a part cannot annotate, and the frame form fails outright.
    const source = [
      'const deck = frame(0, 0, 20).tilt(12, "-y");',
      "const sensor = [10, -5, 33];",
      "const [u, v, w] = deck.toLocal(sensor);",
      "const top = deck.toWorld(sensor);",
      "return box(1, 1, w).at(u, v, top[2]);",
    ].join("\n");
    expect(problemsFor(source).map((problem) => problem.message)).toEqual([]);
    // a wrong type in every form is still reported
    expect(problemsFor('const deck = frame();\nreturn box(1, 1, deck.toLocal("up")[2]);').length).toBeGreaterThan(0);
  });

  test("local numbers are not a place, and an axis to reach along has no sign", () => {
    const local = problemsFor("const deck = frame();\nreturn box(1, 1, 1).in(deck.toLocal(frame(1, 2, 3)));");
    expect(local.map((problem) => problem.message).join("\n")).toContain("not assignable");
    const signed = problemsFor('const deck = frame();\nreturn box(1, 1, 1).in(deck.reach("+y", { z: 4 }));');
    expect(signed.map((problem) => problem.message).join("\n")).toContain("not assignable");
    // a frame is world numbers already, so toWorld does not take one
    const world = problemsFor("const deck = frame();\nreturn box(1, 1, 1).in(deck.toWorld(frame(1, 2, 3)));");
    expect(world.map((problem) => problem.message).join("\n")).toContain("No overload matches");
  });
});

describe("anchors, in the editor", () => {
  test("anchor, anchors and mate are offered on a shape", () => {
    const source = "const board = box(21, 51, 1);\nboard.";
    analyzer.setPart(source);
    const labels = analyzer.completions(source.length).map((entry) => entry.label);
    for (const name of ["anchor", "anchors", "mate"]) expect(labels).toContain(name);
  });

  test("declaring returns the shape, reading returns a frame, and an import's anchor is a frame", () => {
    const source = [
      "const pcb = box(21, 51, 1);",
      'const board = pcb.anchor("usb", pcb.face("-y")).at(0, 0, 3);',
      'const mouth = board.anchor("usb");',
      'const plug = box(8, 20, 2).anchor("tip", frame()).mate(frame(), mouth.at(0, 0, 0.2));',
      'const fromPart = importPart("boards/pico").anchor("usb");',
      "return union(board, plug, box(1, 1, 1).in(fromPart), box(1, 1, 1).in(Object.values(board.anchors())[0]));",
    ].join("\n");
    expect(problemsFor(source).map((problem) => problem.message)).toEqual([]);
  });

  test("a frame read off a shape is not a shape, and a name is not a frame to mate", () => {
    const read = problemsFor('const b = box(1, 1, 1).anchor("a", frame());\nreturn b.anchor("a").fillet(1, ">Z");');
    expect(read.map((problem) => problem.message).join("\n")).toContain("does not exist on type 'Frame'");
    const named = problemsFor('const b = box(1, 1, 1).anchor("a", frame());\nreturn b.mate("a", frame());');
    expect(named.map((problem) => problem.message).join("\n")).toContain("not assignable");
  });
});
