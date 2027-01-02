import { isObject, list, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { takeReturnedBrief, type Brief } from "./brief";
import { checkNamesError, checkShapeError, judgedInOneBuild, mechanismOf, type BodyNames, type Check, type GraphMechanism, type Part } from "./checks";
import { stamped } from "./features";
import { frameToAst, serializeFrameRef, type VisitShape } from "./frame-ref";
import { Frame, symbolicRefOf } from "./frames";
import { Group, groupMembersOf } from "./group";
import { HolesTraced } from "./holes";
import { noVariants } from "./imports";
import { PART_KEYS, editDistance } from "./modules";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { type V3 } from "./text-layout";
import { type TreatmentSource, type Vec3 } from "./types";

// ---------------------------------------------------------------------------
// Flattening
// ---------------------------------------------------------------------------

/** @internal The flattened graph `build` returns. */
export interface Doc {
  units: "mm";
  root: number;
  nodes: Record<string, unknown>[];
  /** Features the graph uses that an older host cannot read; see `GRAPH_FEATURES` in features.ts. */
  requires?: Requirement[];
  /** The part's own checks, judged on every build; see {@link Check}. */
  checks?: Check[];
  /** Bodies that move together on one drive, every law sampled into knots; see {@link Mechanism}. */
  mechanism?: GraphMechanism;
  /** The same, several of them, each by its name and on a drive of its own; see {@link Movement}. */
  movements?: GraphMechanism[];
  /** What the part is for, judged on every build; see {@link brief}. */
  brief?: Brief;
  /** The frames the bodies name, where each body is returned, for the kernel to measure; see {@link Shape.anchor}. */
  anchors?: GraphAnchor[];
}

/** @internal An anchor as the graph carries it: inert, measured against its body and nothing more. */
export interface GraphAnchor {
  name: string;
  /** The named body it is on; absent for a part in one shape. */
  body?: string;
  origin: Vec3;
  z: Vec3;
}

/** @internal A feature a graph needs, in words a host that has never heard of it can print. */
export interface Requirement {
  feature: string;
  /** The last release that cannot read it. */
  after: string;
  what: string;
}

/**
 * The tags a print trick's `on` names, as a list, or undefined for every
 * hole; refuses an option the trick does not take, an empty `on` and a tag
 * that is not a name.
 */
function printTrickTags(trick: string, options: unknown, keys: string[], verb: string): string[] | undefined {
  const example = `.${trick}({ on: "axle_bore" })`;
  if (!isObject(options)) throw new Error(`${trick} takes an options object, { ${keys.join(", ")} }: ${example}`);
  const negated = ["except", "not", "skip", "exclude", "keep"].find((key) => key in options);
  if (negated) {
    throw new Error(
      `${trick} has no ${negated}: name the holes to ${verb} instead, by the tags on their cutters, ${example}; every hole on does not name is left as drawn`,
    );
  }
  const unknown = unknownKeys(options as Record<string, unknown>, keys, (key, value) =>
    ["tag", "tags", "only", "hole", "holes", "names", "features"].includes(key) ? spelled("on", value) : undefined,
  );
  if (unknown) throw new Error(`${trick}'s options ${unknown}; it takes ${list(keys.map((k) => `\`${k}\``))}`);
  if (!("on" in options)) return undefined;
  const on = (options as { on?: unknown }).on;
  if (on === undefined) {
    throw new Error(
      `${trick}'s on is undefined, which would ${verb} every hole: a tag read from a key that is not there? Name the tags on the cutters of the holes to ${verb}, ${example}, or leave on out to ${verb} every hole`,
    );
  }
  const tags = Array.isArray(on) ? on : [on];
  if (tags.length === 0 || !tags.every((tag) => typeof tag === "string" && tag.length > 0)) {
    throw new Error(
      `${trick}'s on names the tags on the cutters of the holes to ${verb}: ${example}, or a list of them; leave it off to ${verb} every hole. Got ${describeArgument(on)}`,
    );
  }
  return [...new Set(tags as string[])];
}

/** Steps cut for one way up are overhangs printed another. */
function refuseSteppedAnotherWay(shape: Shape, who: string, why: string): void {
  const stepped = shape.steppedUpDirection;
  const printed = shape.printedUpDirection ?? [0, 0, 1];
  if (stepped && stepped.some((n, axis) => Math.abs(n - printed[axis]) > 1e-9)) {
    throw new Error(
      `${who} has .${shape.steppedByName}({ up }) for one way up, and ${why}; leave up off ${shape.steppedByName} and it follows .printedUp()`,
    );
  }
}

/** An axis that points up on the printer; see {@link Shape.printedUp}. */
export type PrintAxis = "+x" | "x" | "-x" | "+y" | "y" | "-y" | "+z" | "z" | "-z";

// The runners (engine.ts, tools/run.ts, script.rs) say the same thing when a
// script returns neither; not exported, because every export is a name every part sees.
/** @internal What `printedTogether` returns: bodies that go in the returned object under one object's name. */
export class PrintedTogether {
  constructor(readonly bodies: Record<string, Shape>) {}
}

/**
 * Bodies that print as one object in several colours, such as a keychain's
 * base and the colour layers on it: a 3MF gets one object whose parts keep
 * their places, each in its body's `.material({ color })`.
 *
 * - Return it under the object's name: `return { keychain: printedTogether({ base, logo }), lid }`;
 *   the bodies inside keep their own names for checks.
 * - Two or more printed bodies; a `.reference()`, `.made()` or `.bought()` body stays outside.
 * - Without it each body is an object of its own, which a slicer lays on the
 *   bed apart: right for a lid printed beside its box, wrong for colours
 *   stacked on a base.
 *
 * @example
 *     const base = box(40, 20, 3).at(0, 0, 1.5).material({ color: "#202020" });
 *     const stripe = box(30, 4, 0.6).at(0, 0, 3.3).material({ color: "#3cb043" });
 *     return { tag: printedTogether({ base, stripe }) };
 */
export function printedTogether(bodies: Record<string, Shape>): PrintedTogether {
  if (!isObject(bodies) || bodies instanceof Shape) {
    throw new Error(`printedTogether takes the bodies as an object naming each, as printedTogether({ base, logo }); got ${describeArgument(bodies)}`);
  }
  const entries = Object.entries(bodies);
  const notShape = entries.find(([, shape]) => !(shape instanceof Shape));
  if (notShape) {
    throw new Error(`printedTogether's body "${notShape[0]}" is not a shape (it is ${describe(notShape[1])}); every value in it must be one`);
  }
  if (entries.length < 2) {
    throw new Error("printedTogether is for two or more bodies printed as one object; return a lone body by itself: return { base }");
  }
  return new PrintedTogether(bodies);
}

/** One body of a returned object: its own name, the groups it is nested in, outermost first, and the object it prints in. */
interface Returned {
  name: string;
  value: unknown;
  group: string[];
  object?: string;
  /** Original source shape when extracted from a composable `Group`, for marked-material checks. */
  source?: Shape;
}

/**
 * What of a returned object holds its bodies: its `bodies`, or the object itself where they are spread in it.
 *
 * `bodies` was an ordinary group name before it was a key, so it stays one beside another body, and where a check names it.
 */
function holderOfBodies(root: Record<string, unknown>): Record<string, unknown> | Group {
  const { bodies } = root;
  if (!isGroup(bodies) && !(bodies instanceof Group)) return root;
  const spreadBeside = Object.keys(root).some((key) => key !== "bodies" && !PART_KEYS.includes(key));
  return spreadBeside || namesTheGroup(root.checks, "bodies") ? root : bodies;
}

/** Refuse what can be no part whichever way `bodies` is read; never asked of an import, which may hand over more than bodies. */
function refuseMisplacedKeys(root: Record<string, unknown>): void {
  const { bodies } = root;
  if (!("bodies" in root) || bodies instanceof Shape || bodies instanceof PrintedTogether) return;
  if (!isGroup(bodies) && !(bodies instanceof Group)) {
    throw new Error(`bodies is ${describe(bodies)}, not an object naming each body: return { bodies: { base, lid } }`);
  }
  const stray = Object.keys(root).find((key) => key !== "bodies" && !PART_KEYS.includes(key) && !holdsShape(root[key]));
  if (stray !== undefined) {
    const meant = PART_KEYS.find((key) => editDistance(key, stray) <= 2);
    throw new Error(`"${stray}" beside bodies is ${describe(root[stray])}, and the keys that go there are ${list(PART_KEYS)}${meant ? `; write ${meant}` : ""}`);
  }
  if (bodies instanceof Group) return;
  if (Object.keys(bodies).length === 0) throw new Error("bodies is empty; name each body in it: return { bodies: { base, lid } }");
  const wholePart = PART_KEYS.find((key) => key in bodies);
  if (wholePart === undefined) return;
  throw new Error(
    bodies[wholePart] instanceof Shape
      ? `a body cannot be named "${wholePart}": that key is about the whole part; rename the body`
      : `bodies holds ${wholePart}, which is about the whole part; write it beside them: return { bodies: { ... }, ${wholePart} }. ` +
        "An imported part's bodies alone are importPart(...).bodies",
  );
}

function holdsShape(value: unknown): boolean {
  if (value instanceof Shape || value instanceof Group || value instanceof PrintedTogether) return true;
  return isGroup(value) && Object.values(value).some(holdsShape);
}

function namesTheGroup(checks: unknown, group: string): boolean {
  const names = (value: unknown) => value === group || (Array.isArray(value) && value.includes(group));
  return Array.isArray(checks) && checks.some((check) => isObject(check) && Object.entries(check).some(([key, value]) => key !== "why" && names(value)));
}

/** A returned object's bodies in the order written, those in a nested object, a `Group`, or a `printedTogether` one by one. */
function returnedBodies(object: Record<string, unknown>, group: string[] = []): Returned[] {
  return Object.entries(object)
    .filter(([name]) => group.length > 0 || !PART_KEYS.includes(name))
    .flatMap(([name, value]): Returned[] => {
      if (value instanceof PrintedTogether) return Object.entries(value.bodies).map(([inner, shape]) => ({ name: inner, value: shape, group, object: name }));
      if (value instanceof Group) {
        return groupMembersOf(value).map((member) => ({
          name: member.name,
          value: value.body(member.name),
          group: [...group, name, ...member.subGroup],
          object: member.printedTogether,
          source: member.source,
        }));
      }
      // An empty one stays an entry, and one of the whole part's keys in a group too, for `build` to refuse by name.
      if (isGroup(value) && Object.keys(value).length > 0 && !PART_KEYS.includes(name)) return returnedBodies(value, [...group, name]);
      return [{ name, value, group }];
    });
}

/** Whether a value of the returned object is a plain object, which groups the bodies in it. */
function isGroup(value: unknown): value is Record<string, unknown> {
  return isObject(value) && [Object.prototype, null].includes(Object.getPrototypeOf(value));
}

/** The bodies under each name that stands for several: a group, or the object a `printedTogether` prints as. */
function namesOfSeveral(bodies: Returned[]): Map<string, string[]> {
  const under = new Map<string, string[]>();
  for (const { name, group, object } of bodies) {
    for (const several of object === undefined ? group : [...group, object]) under.set(several, [...(under.get(several) ?? []), name]);
  }
  return under;
}

/** Refuse a name used twice, among the bodies and the groups together: a check says one name and means one thing. */
function refuseRepeatedNames(bodies: Returned[]): void {
  const places = new Map<string, string>();
  for (const { name, group, object } of bodies) {
    if (group.length > 0 && PART_KEYS.includes(name)) {
      throw new Error(
        `the group "${group.at(-1)}" holds "${name}", which is about the whole part; write it beside the bodies, return { bodies: { ${group[0]} }, ${name} }. ` +
          "An imported part's bodies alone are importPart(...).bodies",
      );
    }
    const inside = object ?? group.at(-1);
    const where = object ? `inside printedTogether "${object}"` : inside ? `in the group "${inside}"` : undefined;
    const before = places.get(name);
    if (before !== undefined) {
      const said = where ?? before;
      throw new Error(`two bodies are both named "${name}"${said ? `, one ${said}` : ""}; give each body its own name`);
    }
    places.set(name, where ?? "");
  }
  const groupsAt = new Map<string, string>();
  for (const { group } of bodies) {
    group.forEach((name, depth) => {
      const path = JSON.stringify(group.slice(0, depth + 1));
      if (places.has(name)) throw new Error(`"${name}" names a body and a group of them; a check could mean either, so rename one`);
      if (groupsAt.has(name) && groupsAt.get(name) !== path) throw new Error(`two groups are both named "${name}"; give each group its own name`);
      groupsAt.set(name, path);
    });
  }
  const objectsAt = new Map<string, string>();
  for (const { group, object } of bodies) {
    if (object === undefined) continue;
    const place = JSON.stringify(group);
    if ((objectsAt.get(object) ?? place) !== place) throw new Error(`two printedTogether objects are both named "${object}"; give each its own name`);
    objectsAt.set(object, place);
  }
  const twice = bodies.find(({ object }) => object !== undefined && groupsAt.has(object));
  if (twice) throw new Error(`"${twice.object}" names a printedTogether and a group; rename one`);
}

const RETURN_HINT =
  "the script must return a shape, or an object of named shapes for a part in several bodies.\n" +
  "End it with something like:  return body.cut(hole)   or   return { base, lid }";

/**
 * Flatten a shape, or an object of named bodies, into the JSON graph. A
 * script does not need it: returning the part is enough.
 *
 * @remarks
 * Nodes are memoised by identity, so a shape used in several places is one
 * node with several parents, evaluated once, even across bodies.
 */
export function build(
  root: Part,
  treatments?: TreatmentSource[],
  stacks?: (string | undefined)[],
): Doc {
  if (runState.tracingHoles) throw new HolesTraced();
  if (runState.askedVariant !== undefined && !runState.declaredVariants) throw new Error(noVariants("this part", runState.askedVariant));
  const nodes: Record<string, unknown>[] = [];
  const ids = new Map<Shape, number>();

  // A mark changes its shape in place, so it is on every use of that shape. A
  // cutter's material never reaches the part, so a marked shape may cut; only
  // a use that adds its material to another shape is refused.
  const inspected = new Set<Shape>();
  const refuseMarkedMaterial = (s: Shape): void => {
    for (const child of s.materialChildren) {
      if (inspected.has(child)) continue;
      inspected.add(child);
      if (child.referenceBody) {
        throw new Error(
          "a shape marked .reference() is built into another shape; a reference is measured against the part and " +
            "never part of it. Mark only the shape the returned object names, { stack: shape.reference() }, " +
            "or make room for it with a cut: holder.cut(stack.offset(0.2))",
        );
      }
      if (child.madeProcess || child.boughtName) {
        const mark = child.madeProcess ? ".made()" : ".bought()";
        throw new Error(
          `a shape marked ${mark} is built into another shape, where the mark would be lost. ` +
            `Mark only the shape the returned object names, or make room for it with a cut: holder.cut(magnet.offset(0.1))`,
        );
      }
      refuseMarkedMaterial(child);
    }
  };

  const visit: VisitShape = (s: Shape): number => {
    const seen = ids.get(s);
    if (seen !== undefined) return seen;

    // Children first, so their ids exist by the time this node is emitted.
    const kids = s.children.map(visit);
    const node = s.toNode(kids, visit);
    if (s.tagName) node.tag = s.tagName;
    if (s.materialSpec) node.material = s.materialSpec;
    if (s.holeCutter) node.hole_cutter = s.holeCutter;

    let id = nodes.length;
    nodes.push(node);
    ids.set(s, id);
    if (s.roundIndex !== undefined && runState.roundPrimitives[s.roundIndex]) runState.roundPrimitives[s.roundIndex].node = id;
    if (s.treatmentCall) treatments?.push({ node: id, ...s.treatmentCall });
    if (stacks) stacks[id] = s.createdAt;
    for (const { name, frame } of s.__s.definedKernelAnchors) {
      const frameJson = serializeFrameRef(frameToAst(frame), visit);
      const anchorId = nodes.length;
      nodes.push({ op: "define_anchor", child: id, name, frame: frameJson });
      if (stacks) stacks[anchorId] = s.createdAt;
      id = anchorId;
      ids.set(s, id);
    }
    return id;
  };

  if (root instanceof Shape) {
    if (root.printedUpDirection) {
      throw new Error(
        "printedUp names how a body prints, and a part in one shape prints as drawn; to print it another way up, return it as a named body: return { part: shape.printedUp(\"-z\") }",
      );
    }
    if (root.referenceBody) {
      throw new Error(
        "the script returned only a reference; a reference is measured against the part, so return the part " +
          "beside it: return { holder, stack: stack.reference() }",
      );
    }
    if (root.madeProcess || root.boughtName) {
      throw new Error(
        `${root.madeProcess ? ".made()" : ".bought()"} names how a body is made, and a part in one shape is printed; ` +
          "return it as a named body: return { shelf: shape.made(sheet(18)) }",
      );
    }
    refuseSteppedAnotherWay(root, "the part", "a part in one shape prints as drawn");
    refuseMarkedMaterial(root);
    const rootId = visit(root);
    const anchors = Shape.graphAnchors(root);
    return stamped({ units: "mm", root: rootId, nodes, ...(anchors.length && { anchors }) });
  }

  if (Array.isArray(root)) {
    throw new Error(
      "the script returned an array; bodies need names, so return an object instead: " +
        "return { left, right }",
    );
  }
  if (typeof root !== "object" || root === null) throw new Error(RETURN_HINT);
  if (!(root instanceof Group)) refuseMisplacedKeys(root);
  const holder = root instanceof Group ? root : holderOfBodies(root);
  const entries: Returned[] =
    holder instanceof Group
      ? groupMembersOf(holder).map((member) => ({
          name: member.name,
          value: holder.body(member.name),
          group: [...member.subGroup],
          object: member.printedTogether,
          source: member.source,
        }))
      : returnedBodies(holder);
  if (!(root instanceof Group)) {
    if ((root as Record<string, unknown>).brief instanceof Shape) {
      throw new Error('a body cannot be named "brief": that key says what the part is for (read_docs dsl, Brief); rename the body');
    }
    takeReturnedBrief(root);
  }
  // After the brief: a check's frame may visit a cut half, whose gap the brief states.
  const checks = root instanceof Group ? undefined : checksOf(root, visit);
  if (entries.length === 0) {
    throw new Error(
      Object.keys(root).length === 0
        ? "the script returned an empty object; return one shape, or name each body: return { base, lid }"
        : `the script returned ${list(Object.keys(root))} and no bodies; name each body beside: return { bodies: { base, lid }, ${Object.keys(root).join(", ")} }`,
    );
  }
  refuseRepeatedNames(entries);
  const bodies = entries.map(({ name, value: shape, group, object, source }) => {
    if (!(shape instanceof Shape)) {
      if (isGroup(shape) && Object.keys(shape).length === 0) {
        throw new Error(`"${name}" is an empty object, neither a body nor a group of any; give it bodies, or leave it out — where only some variants have it, ...(has && { ${name}: { … } })`);
      }
      const holder = group.length ? `the group "${group.at(-1)}"` : "the returned object";
      throw new Error(
        `body "${name}" is not a shape (it is ${describe(shape)}); every value in ${holder} must be one, a printedTogether({ … }), or a group of them: { display: { ring, glass } }`,
      );
    }
    if (group.some((g) => !g.trim())) throw new Error("a group has an empty name; name each group: return { display: { ring, glass } }");
    if (!name.trim()) throw new Error("a body has an empty name; name each body: return { base, lid }");
    if (shape.referenceBody && shape.printedUpDirection) {
      throw new Error(
        `body "${name}" is a reference and has a print orientation; a reference is never printed, so leave .printedUp() off it`,
      );
    }
    if (object && (shape.referenceBody || shape.madeProcess || shape.boughtName)) {
      const what = shape.referenceBody ? "a reference" : shape.madeProcess ? "made another way" : "bought";
      throw new Error(`body "${name}" prints together in "${object}" but is ${what}; only printed bodies go in printedTogether, so return it beside the object`);
    }
    const marks = [shape.referenceBody && ".reference()", shape.madeProcess && ".made()", shape.boughtName && ".bought()"].filter(Boolean);
    if (marks.length > 1) {
      throw new Error(`body "${name}" is marked ${list(marks as string[])}; a body is either a reference, made, or bought, so keep the one it is`);
    }
    if ((shape.madeProcess || shape.boughtName) && shape.printedUpDirection) {
      throw new Error(
        `body "${name}" has a print orientation but is ${shape.madeProcess ? "made another way" : "bought"}; it is not printed, so leave .printedUp() off it`,
      );
    }
    refuseSteppedAnotherWay(shape, `body "${name}"`, shape.printedUpDirection ? "its .printedUp() says another" : "it prints as drawn");
    const made = shape.madeProcess;
    refuseMarkedMaterial(source ?? shape);
    return {
      name,
      child: visit(shape),
      ...(shape.referenceBody && { reference: true }),
      ...(shape.printedUpDirection && { printed_up: { x: shape.printedUpDirection[0], y: shape.printedUpDirection[1], z: shape.printedUpDirection[2] } }),
      ...(made && { made: { kind: made.kind, thickness_mm: made.thickness, ...(made.material !== undefined && { material: made.material }) } }),
      ...(shape.boughtName && { bought: shape.boughtName }),
      ...(object && { printed_together: object }),
      ...(group.length && { group }),
    };
  });
  if (bodies.every((body) => body.reference)) {
    throw new Error(
      "every body is a reference; a reference is measured against the part, so at least one body must be the " +
        "part itself — leave .reference() off that one",
    );
  }
  const rootId = nodes.length;
  nodes.push({ op: "bodies", bodies });
  const names: BodyNames = { bodies: bodies.map((body) => body.name), several: namesOfSeveral(entries) };
  if (checks !== undefined) {
    checks.forEach((check, index) => {
      const error = checkNamesError(check as Record<string, unknown>, index, names);
      if (error !== undefined) throw new Error(error);
    });
  }
  const judged = checks && judgedInOneBuild(checks, names);
  const moving = root instanceof Group ? {} : mechanismOf(root, names);
  const overMechanism = (checks ?? []).findIndex((check) => check.moves !== undefined || check.pushes !== undefined);
  if (overMechanism >= 0 && !moving.mechanism && !moving.movements) {
    throw new Error(
      `check ${overMechanism + 1} holds over a mechanism and the part has none; say how the bodies move beside them: ` +
        'mechanism: { lever: { turns: { about: "y", at: [0, 0, 40], degrees: [0, -18] } } } (read_docs dsl, Mechanism)',
    );
  }
  const anchors = bodies.flatMap((body, index) => Shape.graphAnchors(entries[index].value as Shape, body.name));
  return stamped({ units: "mm", root: rootId, nodes, ...(judged && { checks: judged }), ...moving, ...(anchors.length && { anchors }) });
}

/** The `checks` list of a returned object, validated, or `undefined` when there is none. */
function checksOf(root: Record<string, unknown>, visit: VisitShape): Check[] | undefined {
  if (!("checks" in root)) return undefined;
  const checks = root.checks;
  if (checks instanceof Shape) {
    throw new Error(
      'a body cannot be named "checks": that key holds the part\'s checks, a list of rules the build must hold (read_docs dsl, Check); rename the body',
    );
  }
  if (!Array.isArray(checks)) {
    throw new Error(
      `checks is ${describe(checks)}, not a list of checks such as [{ clear: ["top", "stacks"], atLeast: 0.2 }] (read_docs dsl, Check)`,
    );
  }
  const read = checks.map((check, index) => motionsThroughFrames(check, `check ${index + 1}`, visit));
  read.forEach((check, index) => {
    const error = checkShapeError(check, index);
    if (error !== undefined) throw new Error(error);
  });
  return read as Check[];
}

/**
 * `turns` and `slides` given a frame for their axis, a hinge or a rail an
 * anchor names, as the graph takes them: a turn about the frame's z through
 * its origin, a slide along its z.
 */
function motionsThroughFrames(holder: unknown, where: string, visit?: VisitShape): unknown {
  if (!isObject(holder) || holder instanceof Shape) return holder;
  const read: Record<string, unknown> = { ...holder };
  const turns = holder.turns;
  if (isObject(turns) && turns.about instanceof Frame) {
    if (turns.at !== undefined) {
      throw new Error(`${where}: turns.about is a frame, which is its own axis and point, its z through its origin; leave at out, or give about as a direction.`);
    }
    const sym = symbolicRefOf(turns.about);
    if (sym) {
      if (!visit) {
        throw new Error(`${where}: mechanism joints need a concrete numeric frame (mechanism laws are sampled before the kernel runs); pass a frame from frame(), a primitive's face(), or a numeric anchor.`);
      }
      const { about: _a, at: _p, ...rest } = turns;
      read.turns = { ...rest, frame: serializeFrameRef(sym, visit) };
    } else {
      read.turns = { ...turns, about: directionWord(turns.about.z), at: [...turns.about.origin] };
    }
  }
  const slides = holder.slides;
  if (isObject(slides) && slides.along instanceof Frame) {
    const sym = symbolicRefOf(slides.along);
    if (sym) {
      if (!visit) {
        throw new Error(`${where}: mechanism joints need a concrete numeric frame (mechanism laws are sampled before the kernel runs); pass a frame from frame(), a primitive's face(), or a numeric anchor.`);
      }
      const { along: _a, ...rest } = slides;
      read.slides = { ...rest, frame: serializeFrameRef(sym, visit) };
    } else {
      read.slides = { ...slides, along: directionWord(slides.along.z) };
    }
  }
  return read;
}

/** A direction as the axis word it is, within rounding, so a check reads "about x", or else its numbers. */
function directionWord(v: V3): PrintAxis | [number, number, number] {
  const words: [PrintAxis, V3][] = [["x", [1, 0, 0]], ["-x", [-1, 0, 0]], ["y", [0, 1, 0]], ["-y", [0, -1, 0]], ["z", [0, 0, 1]], ["-z", [0, 0, -1]]];
  return words.find(([, axis]) => axis.every((c, i) => Math.abs(c - v[i]) < 1e-9))?.[0] ?? [v[0], v[1], v[2]];
}

function describe(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "an array";
  return typeof value === "object" ? "a plain object" : `a ${typeof value}`;
}

export { describe, holderOfBodies, motionsThroughFrames, printTrickTags, returnedBodies };
