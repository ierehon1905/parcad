import { afterEach, describe, expect, test } from "bun:test";
import { Glob } from "bun";
import { readFileSync } from "node:fs";

import * as dsl from "./dsl";
import { __parcadReadPartsWith, __parcadRunPart, __parcadTakeNotes, box, build, type Doc } from "./dsl";

type Returned = Record<string, unknown>;

/** Build `script` as a runner does, with `parts` for the saved parts it imports, and what it returned written another way. */
function run(script: string, parts: Record<string, string> = {}, written = (returned: Returned) => returned): Doc {
  const names = Object.keys(dsl);
  __parcadReadPartsWith((name) => parts[name], dsl as unknown as Record<string, unknown>);
  return __parcadRunPart(() => {
    __parcadTakeNotes();
    return build(written(new Function(...names, dsl.__parcadPartBody(script))(...names.map((name) => dsl[name as keyof typeof dsl]))) as never);
  });
}

afterEach(() => void __parcadTakeNotes());

describe("a brief beside the bodies", () => {
  const envelope = "brief: { envelope: [9, 9, 9] }";

  test("is the brief, and no body", () => {
    const doc = run(`return { a: box(1, 1, 1), ${envelope} };`);
    expect(doc.brief).toEqual({ envelope: [9, 9, 9] });
    expect((doc.nodes.at(-1)?.bodies as { name: string }[]).map((body) => body.name)).toEqual(["a"]);
    // The next part has none of it.
    expect(run("return { a: box(1, 1, 1) };").brief).toBeUndefined();
  });

  test("makes the graph the call makes, holes it sizes included", () => {
    const stated = '{ holeFits: { "M2 self-tap": { diameter: 1.75, because: "coupon" } }, envelope: [30, 30, 9] }';
    const plate = 'const plate = box(20, 20, 5).cut(cylinder(holeDiameter("M2", "self-tap") / 2, 9));';
    const key = run(`${plate}\nreturn { plate, brief: ${stated} };`);
    expect(key).toEqual(run(`brief(${stated});\n${plate}\nreturn { plate };`));
    expect(key.nodes.map((node) => node.r)).toContain(0.875);
  });

  test("sets the gap of a cut half that a check takes its axis from", () => {
    const cut = 'const [p, b] = box(200, 30, 12).splitAt(0, { up: "x", seam: "puzzle" });';
    const checks = 'checks: [{ turns: { body: "p", about: p.face("+z"), degrees: [0, 10] }, clearOf: ["b"], atLeast: 0 }]';
    const key = run(`${cut}\nreturn { p, b, ${checks}, brief: { jointGapMm: 0.5 } };`);
    expect(key).toEqual(run(`brief({ jointGapMm: 0.5 });\n${cut}\nreturn { p, b, ${checks} };`));
    expect(JSON.stringify(key).match(/"gap":[\d.]+/g)).toEqual(['"gap":0.5', '"gap":0.5']);
  });

  test("is refused stated twice, on nothing, in a group or as a body, with the form to write", () => {
    expect(() => run("return { a: box(1, 1, 1), brief: brief({ envelope: [9, 9, 9] }) };")).toThrow(
      "the brief is stated twice, by a brief() call and beside the bodies; keep the one beside them, an object: return { bodies: { part }, brief: { envelope: [95, 70, 16] } }",
    );
    expect(() => run(`return { ${envelope} };`)).toThrow("the script returned brief and no bodies");
    expect(() => run(`return { g: { a: box(1, 1, 1), ${envelope} } };`)).toThrow("return { bodies: { g }, brief }");
    expect(() => run("return { a: box(1, 1, 1), brief: box(1, 1, 1) };")).toThrow('a body cannot be named "brief"');
  });

  test("stays with an imported part", () => {
    const doc = run('return { ...importPart("spacer"), base: box(9, 9, 1) };', { spacer: `return { ring: cylinder(4, 2), ${envelope} };` });
    expect(doc.brief).toBeUndefined();
  });
});

describe("bodies in a key of their own", () => {
  const two = "const base = box(9, 9, 1); const lid = box(9, 9, 1).at(0, 0, 5);";
  const clear = 'checks: [{ clear: ["base", "lid"], atLeast: 1 }]';
  const names = (doc: Doc) => (doc.nodes.at(-1)?.bodies as { name: string; group?: string[] }[]).map(({ name, group }) => [...(group ?? []), name].join("."));

  /** The same return in the other form: its bodies taken out of `bodies`, or put in it. */
  function otherForm({ brief, checks, mechanism, ...bodies }: Returned): Returned {
    const wholePart = Object.fromEntries(Object.entries({ brief, checks, mechanism }).filter(([, value]) => value !== undefined));
    return { ...(bodies.bodies === undefined ? { bodies } : (bodies.bodies as Returned)), ...wholePart };
  }

  test("make the graph they make spread beside the rest, in every part here that has a rest", () => {
    const root = `${import.meta.dir}/../..`;
    let compared = 0;
    for (const path of ["examples", "eval/scripts"].flatMap((dir) => [...new Glob(`${dir}/**/*.js`).scanSync(root)])) {
      const script = readFileSync(`${root}/${path}`, "utf8");
      if (!/^return \{/m.test(script) || !/\b(brief|checks|mechanism)\b/.test(script) || /\b(importPart|import|font|svg)\b/.test(script)) continue;
      expect(run(script, {}, otherForm)).toEqual(run(script));
      compared += 1;
    }
    expect(compared).toBeGreaterThan(20);
  });

  test("may be groups, a group(), or all there is", () => {
    expect(names(run(`${two} return { bodies: { base, top: { lid } }, ${clear} };`))).toEqual(["base", "top.lid"]);
    expect(run(`${two} return { bodies: group({ base, lid }), ${clear} };`).checks).toHaveLength(1);
    expect(names(run(`${two} return { bodies: group({ base, lid }) };`))).toEqual(["base", "lid"]);
    expect(run(`${two} return { bodies: { base, lid } };`)).toEqual(run(`${two} return { base, lid };`));
  });

  test("leave a part saved with a group or a body called bodies as it was", () => {
    expect(names(run(`${two} return { bodies: { base }, lid };`))).toEqual(["bodies.base", "lid"]);
    expect(names(run(`${two} return { bodies: { base }, lid, checks: [{ clear: ["bodies", "lid"], atLeast: 1 }] };`))).toEqual(["bodies.base", "lid"]);
    expect(names(run(`${two} return { bodies: { base, lid }, checks: [{ clear: ["bodies", "lid"], atLeast: 1 }] };`))).toEqual(["bodies.base", "bodies.lid"]);
    expect(names(run(`${two} return { bodies: base, lid };`))).toEqual(["bodies", "lid"]);
  });

  test("are refused with the form to write", () => {
    expect(() => run(`${two} return { bodies: [base, lid] };`)).toThrow("bodies is an array, not an object naming each body: return { bodies: { base, lid } }");
    expect(() => run(`return { bodies: {}, brief: { envelope: [9, 9, 9] } };`)).toThrow("bodies is empty");
    expect(() => run(`${two} return { bodies: { base, lid }, check: [] };`)).toThrow('"check" beside bodies is an array, and the keys that go there are brief, checks and mechanism; write checks');
    expect(() => run(`${two} return { bodies: { base, lid }, breif: { envelope: [9, 9, 9] } };`)).toThrow("write brief");
    expect(() => run(`${two} return { bodies: { base, lid, ${clear} } };`)).toThrow("bodies holds checks, which is about the whole part; write it beside them: return { bodies: { ... }, checks }");
    expect(() => run(`${two} return { bodies: { base, brief: lid } };`)).toThrow('a body cannot be named "brief"');
  });

  test("come out of an import however its part is written", () => {
    const part = (returned: string) => ({ jar: `${two} return ${returned};` });
    for (const jar of [part(`{ base, lid, ${clear} }`), part(`{ bodies: { base, lid }, ${clear}, brief: { envelope: [9, 9, 9] } }`)]) {
      expect(names(run('const jar = importPart("jar"); return { lid: jar.lid };', jar))).toEqual(["lid"]);
      expect(names(run('return { bodies: { ...importPart("jar").bodies, pin: box(1, 1, 1).at(0, 0, 9) } };', jar))).toEqual(["base", "lid", "pin"]);
      const spread = run('return { ...importPart("jar"), pin: box(1, 1, 1).at(0, 0, 9) };', jar);
      expect([names(spread), spread.checks?.length, spread.brief]).toEqual([["base", "lid", "pin"], 1, undefined]);
      expect(() => run('return { bodies: { ...importPart("jar") } };', jar)).toThrow("An imported part's bodies alone are importPart(...).bodies");
    }
    // What a part hands its importer beside its bodies is the importer's to read, as before.
    expect(names(run('const { lid, wall } = importPart("jar"); return { lid: lid.at(0, 0, wall) };', part("{ base, lid, wall: 2 }")))).toEqual(["lid"]);
    expect(names(run('const jar = importPart("jar"); return { lid: jar.bodies.lid.at(0, 0, jar.wall) };', part("{ bodies: { base, lid }, wall: 2 }")))).toEqual(["lid"]);
    expect(names(run('return { board: importPart("jar").bodies.at(0, 0, 3) };', part(`{ bodies: group({ base, lid }), ${clear} }`)))).toEqual(["board.base", "board.lid"]);
  });

  test("are never dropped unsaid when an import has none to spread", () => {
    const beside = 'return { bodies: { ...importPart("jar").bodies, pin: box(1, 1, 1).at(0, 0, 9) } };';
    const jar = (returned: string) => ({ jar: `${two} return ${returned};` });
    expect(names(run(beside, jar("group({ base, lid })")))).toEqual(["base", "lid", "pin"]);
    expect(names(run('return { bodies: importPart("jar").bodies() };', jar("group({ base, lid })")))).toEqual(["base", "lid"]);
    expect(() => run(beside, jar("base"))).toThrow('jar returns one shape, so it has no bodies to spread; name it: bodies: { jar: importPart("jar") }');
    expect(() => run(beside, jar("{ bodies: group({ base, lid }) }"))).toThrow("is not a shape");
    // The one old form that changed: a group called bodies, spread into a part whose own check names it, is refused by name.
    expect(() => run('return { ...importPart("jar"), pin: box(1, 1, 1).at(0, 0, 9), checks: [{ clear: ["bodies", "pin"], atLeast: 1 }] };', jar("{ bodies: { base, lid } }"))).toThrow(
      'names a body "bodies" the returned object does not have; its bodies are "base", "lid" and "pin"',
    );
  });
});

describe("a key written one level too deep, or under another name", () => {
  const built = (check: unknown) => () => build({ b: box(9, 9, 9), checks: [check as never] });

  test("is told where it goes", () => {
    expect(built({ wall: { min: 1.2, ignore: ["edge"] } })).toThrow('check 1: ignore goes beside wall, not inside it: { wall: { min: 1.2 }, ignore: ["edge"] }.');
    expect(built({ holes: { diameter: 3, along: "x" } })).toThrow('check 1: holes has no key "along" (write axis: "x" instead)');
    expect(built({ size: { is: [9, 9, 9], tol: 0.1 } })).toThrow('check 1: size has no key "tol"; its keys are is and max.');
    expect(built({ wall: { min: 1.2 }, ignore: ["edge"] })).not.toThrow();
  });

  test("rotate says the same of three angles in an array, and an edge role of an outside rim", () => {
    expect(() => box(1, 1, 1).rotate([90, 0, 0] as never, undefined as never)).toThrow("Three angles is the OpenSCAD form; here it is three calls");
    expect(() => box(1, 1, 1).edges({ role: "outer" as never })).toThrow('An outside rim is a circle that is no hole: { curve: "circle", facing: "+z", not: { role: "hole" } }');
  });
});
