import { describe, expect, test } from "bun:test";
import * as dsl from "./dsl";
import { readFile } from "./modules";

const api = dsl as unknown as Record<string, unknown>;
const names = Object.keys(api);

type Project = Record<string, string>;

/** Build `files`' part.js in `variant`, as a runner does, with `parts` to import. */
function run(files: Project | string, variant?: string, parts: Record<string, Project | string> = {}) {
  const project = (held: Project | string): Project => (typeof held === "string" ? { "part.js": held } : held);
  const own = project(files);
  const of = (part: string | undefined) => {
    if (part === undefined) return own;
    if (!(part in parts)) throw new Error(`no part ${part}`);
    return project(parts[part]);
  };
  dsl.__parcadReadPartsWith((name) => of(name)["part.js"], api);
  dsl.__parcadReadFilesWith({ read: (part, file) => of(part)[file], body: (_part, file, text, isModule) => readFile(file, text, isModule).body });
  dsl.__parcadTakeNotes();
  const fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", own["part.js"])), undefined, "part.js");
  const graph = dsl.__parcadRunPart(
    () => {
      dsl.__parcadTakeNotes();
      return dsl.build(fn(...names.map((n) => api[n])) as dsl.Part);
    },
    undefined,
    variant,
  );
  return { graph, variants: dsl.__parcadTakeVariants() };
}

const size = (built: { graph: dsl.Doc }) => (built.graph.nodes[0] as unknown as { size: { x: number; y: number; z: number } }).size;

const PLATE = `const p = partParams({ width: 80, depth: 40, lid: true, screws: (q) => (q.width > 60 ? 4 : 2) }, {
  variants: { small: { width: 50 }, open: { lid: false } },
  refuse: (q) => q.width < 30 && "no room for the screws; make width 30 or more.",
});
return box(p.width, p.depth, p.screws);`;

describe("partParams with variants", () => {
  test("a runner that asks for none builds the defaults, and says what the part is made in", () => {
    const built = run(PLATE);
    expect(size(built)).toEqual({ x: 80, y: 40, z: 4 });
    expect(built.variants).toEqual({
      default: "default",
      built: "default",
      variants: [
        { name: "default", params: { width: 80, lid: true, screws: 4 } },
        { name: "small", params: { width: 50, lid: true, screws: 2 } },
        { name: "open", params: { width: 80, lid: false, screws: 4 } },
      ],
    });
  });

  test("a named one is its overrides over the defaults, derived defaults worked out again", () => {
    const built = run(PLATE, "small");
    expect(size(built)).toEqual({ x: 50, y: 40, z: 2 });
    expect(built.variants?.built).toBe("small");
    expect(size(run(PLATE, "default"))).toEqual({ x: 80, y: 40, z: 4 });
  });

  test("the choice does not outlive its run", () => {
    run(PLATE, "small");
    expect(size(run(PLATE))).toEqual({ x: 80, y: 40, z: 4 });
  });

  test("a variant that overrides nothing names the part as it opens, and comes first", () => {
    const named = (variants: string) => run(`partParams({ a: 1 }, { variants: ${variants} });\nreturn box(1, 1, 1);`).variants;
    expect(named("{ big: { a: 2 }, usual: {} }")).toMatchObject({ default: "usual", variants: [{ name: "usual" }, { name: "big" }] });
    expect(named("{ big: { a: 2 }, usual: { a: 1 } }")?.default).toBe("usual");
    expect(named("{ default: {}, big: { a: 2 } }")?.variants.map((v) => v.name)).toEqual(["default", "big"]);
  });

  test("called in a module file, it is the part's own, and the second call is still refused", () => {
    const files = {
      "part.js": 'import { p } from "./params.js";\nimport { plate } from "./lib.js";\nreturn plate();',
      "params.js": "export const p = partParams({ width: 80 }, { variants: { small: { width: 50 } } });\n",
      "lib.js": 'import { p } from "./params.js";\nexport const plate = () => box(p.width, 10, 2);\n',
    };
    expect(size(run(files, "small")).x).toBe(50);
    expect(() => run({ ...files, "part.js": `${files["part.js"].replace("return", "partParams({ a: 1 });\nreturn")}` })).toThrow("once per part");
  });

  test("a brief after the holes it sizes runs the part again in the same variant", () => {
    const built = run(
      `const p = partParams({ wide: false }, { variants: { wide: { wide: true } } });
const bore = cylinder(holeDiameter("M3", "normal") / 2, 10);
brief({ envelope: [99, 99, 99], holesPrintSmallerByMm: 0.2, drawHolesLarger: true });
return box(p.wide ? 60 : 30, 20, 4).cut(bore);`,
      "wide",
    );
    const cuboid = built.graph.nodes.find((node) => (node as { op: string }).op === "cuboid") as unknown as { size: { x: number } };
    expect(cuboid.size.x).toBe(60);
    expect(built.variants?.built).toBe("wide");
  });
});

describe("what partParams refuses, naming the fix", () => {
  const refused = (source: string, variant?: string) => {
    try {
      run(`${source}\nreturn box(1, 1, 1);`, variant);
    } catch (e) {
      return (e as Error).message;
    }
    return "";
  };

  test("a variant there is not, and one asked of a part that has none", () => {
    expect(refused("partParams({ a: 1 }, { variants: { small: { a: 2 } } });", "Small")).toBe(
      'this part has no variant "Small"; write "small"; its variants are "default" and "small"',
    );
    expect(refused("partParams({ a: 1 });", "small")).toContain('variant "small" was asked for, and this part declares no variants');
    expect(refused("", "small")).toContain("{ variants: { small: { width: 50 } } }");
  });

  test("a key the part does not take and a value of another type, in any variant, whichever is built", () => {
    const variants = (written: string) => refused(`partParams({ compact: false, width: 80, n: (q) => (q.compact ? 1 : 2) }, { variants: ${written} });`);
    expect(variants("{ c: { Compact: true } }")).toBe(
      'variant "c" sets Compact (write compact), which this part does not take; it takes compact (default false), width (default 80) and n (default 2)',
    );
    expect(variants("{ c: { compact: 1 } }")).toBe('variant "c" gives compact as 1, a number; its default is false, a boolean');
    expect(variants('{ c: { n: "two" } }')).toBe('variant "c" gives n as "two", a string; its default is 2, a number');
    expect(variants("{ c: true }")).toContain("or {} for the part as it opens");
  });

  test("two variants that are one part, names that are taken, and a name no file could have", () => {
    const variants = (written: string) => refused(`partParams({ a: 1, b: 1 }, { variants: ${written} });`);
    expect(variants("{ x: { a: 2 }, y: { a: 2, b: 1 } }")).toContain('variants "x" and "y" give every parameter the same value');
    expect(variants("{ all: { a: 2 } }")).toContain('"all" asks for every variant');
    expect(variants("{ default: { a: 2 } }")).toContain("that name is the part as it opens");
    expect(variants("{ Default: { a: 2 } }")).toContain('variant "Default": that name is the part as it opens');
    expect(variants('{ "a/b": { a: 2 } }')).toContain("goes into file names");
    expect(variants("{ Tall: { a: 2 }, tall: { a: 3 } }")).toBe(
      'variants "Tall" and "tall" differ only by case, and an export is named after its variant: on macOS and Windows one would overwrite the other; rename one',
    );
    expect(variants('{ "60 mm": { a: 2 }, "10": { a: 3 } }')).toBe(
      'variant "10": a name that is only a number is listed by its size and not where you wrote it; say what it is, like "10 mm"',
    );
    expect(refused("partParams({ a: 1 }, { presets: { x: { a: 2 } } });")).toContain("variants");
  });

  test("values the part's own rule refuses: the defaults, a variant, and a rule that returns no sentence", () => {
    const rule = (defaults: string, variants: string, refuse: string) => refused(`partParams(${defaults}, { variants: ${variants}, refuse: ${refuse} });`);
    expect(rule("{ w: 10 }", "{}", '(q) => q.w < 30 && "make w 30 or more."')).toBe("partParams()'s own defaults are values it refuses: make w 30 or more");
    expect(rule("{ w: 80 }", "{ s: { w: 10 } }", '(q) => q.w < 30 && "make w 30 or more"')).toBe('variant "s" is values this part refuses: make w 30 or more');
    expect(rule("{ w: 80 }", "{ s: { w: 10 } }", "(q) => q.w < 30")).toContain("returns a sentence naming the fix");
    expect(rule("{ w: 80 }", "{ s: { w: 10 } }", '(q) => q.width < 30 && "x"')).toBe("partParams() has no parameter width; it has w");
    expect(rule("{ w: 80 }", "{ s: { w: 10 } }", '(w) => w < 30 && "x"')).toContain("refuse is given every parameter, and takes them for one value");
    for (const allowed of ["0", "NaN", '""', "null", "undefined", "false"]) {
      expect(rule("{ w: 80 }", "{ s: { w: 10 } }", `() => ${allowed}`)).toBe("");
    }
  });

  test("a derived default that reads itself, and one that returns a function", () => {
    expect(refused("partParams({ a: (q) => q.b, b: (q) => q.a });")).toContain("works a out from itself: a reads b reads a");
    expect(refused("partParams({ cell: (q) => () => box(1, 1, 1) });")).toContain("write cell: null");
  });

  test("a default written as the function a parameter takes, which is called as one that works it out", () => {
    const meant = "For a parameter that takes a function, write label: null and use your own when it is null";
    expect(refused('partParams({ n: 3, label: (i) => i + "a" });')).toBe(
      `partParams() works label out from the other parameters, and its function takes them for one value; read the ones it needs, label: (q) => q.n. ${meant}`,
    );
    const parts = { row: 'const p = partParams({ n: 3, label: (q) => "x" + q.n });\nreturn box(p.n, 1, 1);' };
    expect(() => run('return importPart("row", { label: (i) => String(i) });', undefined, parts)).toThrow(
      `importPart("row") gave label as a function; its default is one because label is worked out from the other parameters, so give its value. ${meant}`,
    );
  });
});

describe("importPart with a variant", () => {
  const desk = PLATE.replace("width: 80", "width: 80");
  const imported = (call: string, parts = { desk } as Record<string, string | Project>) => run(`return ${call};`, undefined, parts);

  test("the variant, then the importer's own values over it; the importer itself has no variants", () => {
    expect(size(imported('importPart("desk", { variant: "small" })'))).toEqual({ x: 50, y: 40, z: 2 });
    expect(size(imported('importPart("desk", { variant: "small", depth: 12 })'))).toEqual({ x: 50, y: 12, z: 2 });
    expect(size(imported('importPart("desk")')).x).toBe(80);
    expect(imported('importPart("desk", { variant: "small" })').variants).toBeUndefined();
  });

  test("the importer's variant is not the imported part's", () => {
    const own = 'const p = partParams({ v: "default" }, { variants: { small: { v: "open" } } });\nreturn importPart("desk", { variant: p.v });';
    expect(size(run(own, "small", { desk })).x).toBe(80);
  });

  test("what it refuses is the importer's line", () => {
    const refused = (call: string, parts?: Record<string, string>) => {
      try {
        imported(call, parts);
      } catch (e) {
        return (e as Error).message;
      }
      return "";
    };
    expect(refused('importPart("desk", { variant: "tiny" })')).toBe('desk has no variant "tiny"; its variants are "default", "small" and "open"');
    expect(refused('importPart("desk", { width: 20 })')).toBe(
      'importPart("desk") asks for values desk refuses: no room for the screws; make width 30 or more. The nearest variant it declares is "small"',
    );
    expect(refused('importPart("desk", { variant: "small", hieght: 3 })')).toContain("was given hieght, which desk does not take; it takes width (default 80)");
    expect(refused('importPart("plain", { variant: "small" })', { plain: "partParams({ a: 1 });\nreturn box(1, 1, 1);" })).toContain("plain declares no variants");
    expect(refused('importPart("bare", { variant: "small" })', { bare: "return box(1, 1, 1);" })).toContain("bare declares no variants");
  });

  test("a part that already takes a parameter called variant keeps it", () => {
    const parts = { foot: 'const p = partParams({ variant: "round" });\nreturn p.variant === "square" ? box(2, 2, 2) : box(1, 1, 1);' };
    expect(size(imported('importPart("foot", { variant: "square" })', parts)).x).toBe(2);
  });

  test("a multi-body part's checks come along when it is spread, less the ones across its variants", () => {
    const parts = {
      pair: `partParams({ a: 1 }, { variants: { b: { a: 2 } } });
const top = box(2, 2, 2).at(0, 0, 5);
const base = box(2, 2, 2);
return { top, base, checks: [{ clear: ["top", "base"], atLeast: 1 }, { sameInEvery: "base" }] };`,
    };
    const built = run('return { ...importPart("pair"), foot: box(1, 1, 1).at(0, 0, 20) };', undefined, parts);
    expect((built.graph as { checks?: unknown[] }).checks).toEqual([{ clear: ["top", "base"], atLeast: 1 }]);
  });
});

describe("sameInEvery", () => {
  const pair = (checks: string, rules = "{ variants: { b: { a: 2 } } }") =>
    run(`const p = partParams({ a: 1 }, ${rules});\nreturn { motor: box(2, 2, 2), deck: box(9, 9, p.a).at(0, 0, 9), checks: ${checks} };`);

  test("goes to the host beside the graph, and no single build carries it", () => {
    const built = pair('[{ sameInEvery: ["motor"], inPlace: true, why: "one motor" }, { sameInEvery: "deck" }, { bodies: 2 }]');
    expect((built.graph as { checks?: unknown[] }).checks).toEqual([{ bodies: 2 }]);
    expect(built.variants?.same_in_every).toEqual([
      { body: "motor", in_place: true, why: "one motor" },
      { body: "deck", in_place: false },
    ]);
    expect((pair('[{ sameInEvery: "motor" }]').graph as { checks?: unknown[] }).checks).toBeUndefined();
  });

  test("reads a name as the body before the printedTogether it is in, and a group as all of its bodies", () => {
    const named = (same: string) =>
      run(`const p = partParams({ a: 1 }, { variants: { b: { a: 2 } } });
const tag = box(2, 2, 2);
const stripe = box(2, 2, p.a).at(9, 0, 0);
return { tag: printedTogether({ tag, stripe }), wires: { red: box(1, 1, 1).at(20, 0, 0), blue: box(1, 1, 1).at(30, 0, 0) }, checks: [{ sameInEvery: "${same}" }] };`)
        .variants?.same_in_every?.map(({ body }) => body);
    expect(named("tag")).toEqual(["tag"]);
    expect(named("wires")).toEqual(["red", "blue"]);
  });

  test("is refused on a part with no variants, for a body there is not, and malformed", () => {
    expect(() => pair('[{ sameInEvery: "motor" }]', "{}")).toThrow("this part declares none");
    expect(() => pair('[{ sameInEvery: "moter" }]')).toThrow('names a body "moter"');
    expect(() => pair("[{ sameInEvery: 3 }]")).toThrow('sameInEvery: ["motor"]');
    expect(() => pair("[{ bodies: 2, inPlace: true }]")).toThrow("inPlace: true goes beside sameInEvery");
  });
});
