import { afterEach, describe, expect, test } from "bun:test";

import * as dsl from "./dsl";
import { __parcadReadPartsWith, __parcadRunPart, __parcadTakeNotes, box, build, type Doc } from "./dsl";

/** Build `script` as a runner does, with `parts` for the saved parts it imports. */
function run(script: string, parts: Record<string, string> = {}): Doc {
  const names = Object.keys(dsl);
  __parcadReadPartsWith((name) => parts[name], dsl as unknown as Record<string, unknown>);
  return __parcadRunPart(() => {
    __parcadTakeNotes();
    return build(new Function(...names, dsl.__parcadPartBody(script))(...names.map((name) => dsl[name as keyof typeof dsl])));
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
      "the brief is stated twice, by a brief() call and beside the bodies; keep the one beside them, an object: return { part, brief: { envelope: [95, 70, 16] } }",
    );
    expect(() => run(`return { ${envelope} };`)).toThrow("the script returned brief and no bodies");
    expect(() => run(`return { g: { a: box(1, 1, 1), ${envelope} } };`)).toThrow("return { g, brief }");
    expect(() => run("return { a: box(1, 1, 1), brief: box(1, 1, 1) };")).toThrow('a body cannot be named "brief"');
  });

  test("stays with an imported part", () => {
    const doc = run('return { ...importPart("spacer"), base: box(9, 9, 1) };', { spacer: `return { ring: cylinder(4, 2), ${envelope} };` });
    expect(doc.brief).toBeUndefined();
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
