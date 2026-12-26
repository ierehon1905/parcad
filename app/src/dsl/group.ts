import { isObject, list } from "../selectors";
import { type Process } from "./brief";
import { PrintedTogether, describe } from "./build";
import { parseMateOptions } from "./frame-ergonomics";
import {
  type KernelAnchorStatus,
  type PlacementAnchorAst,
  anchorStringToAst,
  declareKernelAnchor,
  frameToAst,
  prepareForPlace,
  readKernelAnchor,
  serializeFrameRef,
  serializePlacementAnchor,
} from "./frame-ref";
import { ANCHOR_NAME, Frame, anchorSides, byNearness, isLocalFrame, isPoint, makeSymbolicFrame } from "./frames";
import { type ImportedPart } from "./imports";
import { axisVector, describeArgument } from "./selections";
import { Shape } from "./shape";
import { type MateOptions, type Vec3 } from "./types";

interface GroupMemberMeta {
  name: string;
  /** Original member shape (checked for disallowed marked-material fusion). */
  source: Shape;
  /** Sub-group path carried from nested groups or plain objects inside `group(...)`. */
  subGroup: string[];
  reference: boolean;
  printedUp?: [number, number, number];
  made?: Process;
  bought?: string;
  printedTogether?: string;
  kernelAnchors: Record<string, KernelAnchorStatus>;
}

interface GroupState {
  readonly node: Shape;
  readonly members: readonly GroupMemberMeta[];
  readonly declared: Set<string>;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return isObject(value) && [Object.prototype, null].includes(Object.getPrototypeOf(value));
}

function memberMarksNode(meta: GroupMemberMeta): Record<string, unknown> {
  return {
    ...(meta.reference && { reference: true }),
    ...(meta.printedUp && { printed_up: { x: meta.printedUp[0], y: meta.printedUp[1], z: meta.printedUp[2] } }),
    ...(meta.made && {
      made: {
        kind: meta.made.kind,
        thickness_mm: meta.made.thickness,
        ...(meta.made.material !== undefined && { material: meta.made.material }),
      },
    }),
    ...(meta.bought && { bought: meta.bought }),
    ...(meta.printedTogether && { printed_together: meta.printedTogether }),
  };
}

function mergeMemberAnchors(
  sets: Record<string, KernelAnchorStatus>[],
): Record<string, KernelAnchorStatus> {
  const merged: Record<string, KernelAnchorStatus> = {};
  for (const map of sets) {
    for (const [name, status] of Object.entries(map)) {
      if (!(name in merged)) {
        merged[name] = status;
      } else {
        merged[name] = "ambiguous";
      }
    }
  }
  return merged;
}

function validateMemberMarks(name: string, shape: Shape, object?: string): void {
  if (!name.trim()) throw new Error("a body in a group has an empty name; name each body: group({ pcb, usb })");
  if (shape.referenceBody && shape.printedUpDirection) {
    throw new Error(`body "${name}" is a reference and has a print orientation; a reference is never printed, so leave .printedUp() off it`);
  }
  if (object && (shape.referenceBody || shape.madeProcess || shape.boughtName)) {
    const what = shape.referenceBody ? "a reference" : shape.madeProcess ? "made another way" : "bought";
    throw new Error(`body "${name}" prints together in "${object}" but is ${what}; only printed bodies go in printedTogether`);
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
}

function collectMembers(
  entries: Record<string, unknown>,
  subGroup: string[],
  out: { meta: GroupMemberMeta; prepared: Shape }[],
): void {
  for (const [key, value] of Object.entries(entries)) {
    if (value instanceof Shape) {
      validateMemberMarks(key, value);
      const { child, kernelAnchors } = prepareForPlace(value);
      out.push({
        meta: {
          name: key,
          source: value,
          subGroup,
          reference: value.referenceBody,
          printedUp: value.printedUpDirection,
          made: value.madeProcess,
          bought: value.boughtName,
          kernelAnchors,
        },
        prepared: child,
      });
      continue;
    }
    if (value instanceof Group) {
      for (const m of value.__g.members) {
        const extracted = value.body(m.name);
        out.push({
          meta: {
            ...m,
            subGroup: [...subGroup, key, ...m.subGroup],
          },
          prepared: extracted,
        });
      }
      continue;
    }
    if (value instanceof PrintedTogether) {
      for (const [inner, shape] of Object.entries(value.bodies)) {
        validateMemberMarks(inner, shape, key);
        const { child, kernelAnchors } = prepareForPlace(shape);
        out.push({
          meta: {
            name: inner,
            source: shape,
            subGroup,
            reference: shape.referenceBody,
            printedUp: shape.printedUpDirection,
            made: shape.madeProcess,
            bought: shape.boughtName,
            printedTogether: key,
            kernelAnchors,
          },
          prepared: child,
        });
      }
      continue;
    }
    if (isPlainObject(value) && Object.keys(value).length > 0) {
      collectMembers(value, [...subGroup, key], out);
      continue;
    }
    throw new Error(
      `group's entry "${key}" is not a shape or group (it is ${describe(value)}); every value in group({ ... }) must be a Shape, Group, or printedTogether({ ... })`,
    );
  }
}

/**
 * A composable multi-body sub-assembly created by {@link group}. Transform,
 * place, anchor, and mate it as one rigid unit while keeping every body unfused
 * with its own name, material, and `.bought()` / `.made()` / `.printedUp()` /
 * `.reference()` mark.
 *
 * - Return it directly (`return board`) or under a key (`return { shell, board }`).
 * - Single-solid ops (`.fillet()`, `.chamfer()`, `.shell()`, `.cut()`, `union()`)
 *   refuse a group; pick one body with `.body("name")` instead.
 *
 * @example
 *     const pcb = box(40, 25, 1.6).material({ color: "#1d6f42" }).bought("PCB");
 *     const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).material({ color: "#b8bec8" }).bought("USB-C");
 *     const board = group({ pcb, usb }).anchor("usb", usb.face("+x"));
 *     return board.in(frame(0, 0, 10).tilt(15, "+y"), "bottom");
 */
export class Group {
  /** @internal */
  readonly __g: GroupState;

  /** @internal */
  constructor(node: Shape, members: readonly GroupMemberMeta[]) {
    this.__g = { node, members, declared: new Set<string>() };
  }

  /** Move every body in this group by `x`, `y`, `z` millimetres. */
  translate(x: number, y: number, z = 0): Group {
    if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
      const given = [x, y, z].map(describeArgument).join(", ");
      throw new Error(`group.translate takes three finite distances in mm: .at(x, y, z). Got .at(${given}).`);
    }
    const next = new Shape(([child]) => ({ op: "translate", child, by: { x, y, z } }), [this.__g.node]);
    next.__s.symbolicFrame = true;
    next.__s.kernelAnchors = { ...this.__g.node.__s.kernelAnchors };
    return new Group(next, this.__g.members);
  }

  /** Alias for {@link Group.translate}. */
  at(x: number, y: number, z = 0): Group {
    return this.translate(x, y, z);
  }

  /** Rotate every body in this group about `axis` by `degrees` (or about `{ at: [x, y, z] }`). */
  rotate(
    axis: Vec3 | "x" | "y" | "z" | [number, number, number],
    degrees: number,
    options?: { at?: [number, number, number] },
  ): Group {
    const a = axisVector(axis);
    const pivot = (options as { at?: unknown } | undefined)?.at;
    const pivotOk =
      options === undefined ||
      (isObject(options) &&
        Object.keys(options).every((k) => k === "at") &&
        Array.isArray(pivot) &&
        pivot.length === 3 &&
        pivot.every((n) => typeof n === "number" && Number.isFinite(n)));
    if (!a || !Number.isFinite(degrees) || !pivotOk) {
      throw new Error(
        `group.rotate takes an axis and an angle in degrees: .rotate("z", 90) or .rotate("x", 30, { at: [0, 10, 0] }).`,
      );
    }
    if (pivot) {
      const [px, py, pz] = pivot as [number, number, number];
      return this.translate(-px, -py, -pz).rotate(axis, degrees).translate(px, py, pz);
    }
    const next = new Shape(([child]) => ({ op: "rotate", child, axis: a, degrees }), [this.__g.node]);
    next.__s.symbolicFrame = true;
    next.__s.kernelAnchors = { ...this.__g.node.__s.kernelAnchors };
    return new Group(next, this.__g.members);
  }

  /** Reflect every body in this group in the plane through the origin with normal `axis`. */
  mirror(axis: Vec3 | "x" | "y" | "z"): Group {
    const normal = axisVector(axis);
    if (!normal) {
      throw new Error(`group.mirror takes a plane normal ("x", "y", "z", or { x, y, z }); got ${describeArgument(axis)}.`);
    }
    const next = new Shape(([child]) => ({ op: "mirror", child, normal }), [this.__g.node]);
    next.__s.symbolicFrame = true;
    next.__s.kernelAnchors = { ...this.__g.node.__s.kernelAnchors };
    return new Group(next, this.__g.members);
  }

  /** Scale every body in this group about the origin by one uniform factor or three per-axis factors. */
  scale(x: number, y = x, z = x): Group {
    if (![x, y, z].every((f) => Number.isFinite(f) && f !== 0)) {
      throw new Error(`group.scale takes one or three non-zero factors; got .scale(${[x, y, z].map(describeArgument).join(", ")}).`);
    }
    const uniform = Math.abs(x - y) <= 1e-9 && Math.abs(y - z) <= 1e-9;
    const next = new Shape(([child]) => ({ op: "scale", child, by: { x, y, z } }), [this.__g.node]);
    next.__s.symbolicFrame = true;
    const skewed = (map: Record<string, KernelAnchorStatus>): Record<string, KernelAnchorStatus> => {
      if (uniform) return { ...map };
      const out: Record<string, KernelAnchorStatus> = {};
      for (const [k, v] of Object.entries(map)) out[k] = v === "ambiguous" ? "ambiguous" : "skewed";
      return out;
    };
    next.__s.kernelAnchors = skewed(this.__g.node.__s.kernelAnchors);
    const members = this.__g.members.map((m) => ({ ...m, kernelAnchors: skewed(m.kernelAnchors) }));
    return new Group(next, members);
  }

  /**
   * Place this group as one rigid unit in `frame`, aligning its combined
   * bounding box when `anchor` names box sides (such as `"bottom"` or `"center"`).
   */
  in(frame: Frame, anchor?: string): Group {
    if (isLocalFrame(frame)) {
      throw new Error(
        `in takes a frame in world mm, not a local frame from toLocal(); convert it with frame.toWorld(local) first.`,
      );
    }
    if (!(frame instanceof Frame)) {
      throw new Error(`group.in takes a frame: board.in(base.face("+z"), "bottom"). Got .in(${describeArgument(frame)}).`);
    }
    const anchorNames = Object.keys(this.__g.node.__s.kernelAnchors);
    if (typeof anchor === "string" && typeof anchorSides(anchor) === "string" && anchorNames.includes(anchor)) {
      throw new Error(
        `in's anchor names sides of the group's combined box, and "${anchor}" is a named anchor on this group: ` +
          `to mate that anchor onto a frame, write group.mate(group.anchor(${JSON.stringify(anchor)}), frame).`,
      );
    }
    const targetAst = frameToAst(frame);
    const anchorAst: PlacementAnchorAst = anchor === undefined ? { kind: "origin" } : anchorStringToAst(anchor);
    const next = new Shape(
      ([childId], visit) => ({
        op: "place",
        child: childId,
        target: serializeFrameRef(targetAst, visit),
        anchor: serializePlacementAnchor(anchorAst, visit),
      }),
      [this.__g.node],
    );
    next.__s.symbolicFrame = true;
    next.__s.kernelAnchors = { ...this.__g.node.__s.kernelAnchors };
    return new Group(next, this.__g.members);
  }

  /**
   * Move this group as one rigid unit so `mine` meets `target` facing it by
   * default, or coplanar with `{ flush: true }`, with optional `{ gap, turn }`.
   * Accepts two frames or another part/group and a shared anchor name.
   */
  mate(mine: Frame, target: Frame, options?: MateOptions): Group;

  mate(target: Shape | Group | ImportedPart, name: string, options?: MateOptions): Group;

  mate(mine: Frame | Shape | Group | ImportedPart, target: Frame | string, options?: MateOptions): Group {
    const readsAnchors = (part: unknown): part is { anchor(name: string): Frame } =>
      part instanceof Shape || part instanceof Group || (isObject(part) && typeof (part as { anchor?: unknown }).anchor === "function");
    if (typeof target === "string" && readsAnchors(mine)) {
      return this.mate(this.anchor(target), mine.anchor(target), options);
    }
    if (!(mine instanceof Frame) || !(target instanceof Frame)) {
      throw new Error(
        `group.mate takes two frames (board.mate(board.anchor("usb"), shell.anchor("port"), { gap: 0.2 })) or another part and a shared anchor name (board.mate(shell, "usb")).`,
      );
    }
    const opts = parseMateOptions(options, "group.mate");
    const targetAst = frameToAst(target);
    const mineAst = frameToAst(mine);
    const anchorAst: PlacementAnchorAst = {
      kind: "mate_frame",
      frame: mineAst,
      ...(opts.gap ? { gap: opts.gap } : {}),
      ...(opts.turn ? { turn: opts.turn } : {}),
      ...(opts.flush ? { flush: true } : {}),
    };
    const next = new Shape(
      ([childId], visit) => ({
        op: "place",
        child: childId,
        target: serializeFrameRef(targetAst, visit),
        anchor: serializePlacementAnchor(anchorAst, visit),
      }),
      [this.__g.node],
    );
    next.__s.symbolicFrame = true;
    next.__s.kernelAnchors = { ...this.__g.node.__s.kernelAnchors };
    return new Group(next, this.__g.members);
  }

  /**
   * Declare a named frame on this group (`group.anchor("usb", frame)`) or read
   * one (`group.anchor("usb")`). Member anchors are also readable on the group.
   */
  anchor(name: string): Frame;
  anchor(name: string, frame: Frame): Group;
  anchor(name: string, frame?: Frame): Frame | Group {
    if (typeof name !== "string" || !ANCHOR_NAME.test(name)) {
      throw new Error(
        `group.anchor's name must start with a letter and use only letters, digits, '-' or '_'; got ${describeArgument(name)}.`,
      );
    }
    if (frame === undefined) {
      const status = this.__g.node.__s.kernelAnchors[name];
      if (!status) {
        const names = Object.keys(this.__g.node.__s.kernelAnchors);
        if (!names.length) {
          throw new Error(`this group has no anchors, so none is called "${name}". Declare one with group.anchor("${name}", frame).`);
        }
        throw new Error(`this group has no anchor "${name}"; its anchors are ${list(byNearness(name, names).map((n) => `"${n}"`))}.`);
      }
      return readKernelAnchor(this.__g.node, name, status);
    }
    if (!(frame instanceof Frame)) {
      const why = isLocalFrame(frame)
        ? "convert a local frame with frame.toWorld(local) first"
        : isPoint(frame)
          ? "make a frame from a point with frame(x, y, z)"
          : "pass a Frame from face(), frame(), or anchor()";
      throw new Error(`group.anchor declares a frame in world mm (${why}); got ${describeArgument(frame)}.`);
    }
    if (this.__g.declared.has(name)) {
      throw new Error(`this group already declares anchor "${name}"; give the second its own name.`);
    }
    this.__g.declared.add(name);
    declareKernelAnchor(this.__g.node, name, frame);
    return this;
  }

  /** Every named anchor carried on this group, keyed by name. */
  anchors(): Record<string, Frame> {
    const out: Record<string, Frame> = {};
    for (const name of Object.keys(this.__g.node.__s.kernelAnchors)) {
      try {
        out[name] = this.anchor(name);
      } catch (e) {
        Object.defineProperty(out, name, {
          enumerable: true,
          get: () => {
            throw e;
          },
        });
      }
    }
    return out;
  }

  /** This group's carried coordinate frame (origin and axes), resolved in the kernel. */
  frame(): Frame {
    return makeSymbolicFrame({ kind: "shape_frame", shape: this.__g.node });
  }

  /**
   * Extract one named body from this group as a single-solid `Shape` at the
   * group's current transformed position (keeping its anchors and body marks).
   */
  body(name: string): Shape {
    const meta = this.__g.members.find((m) => m.name === name);
    if (!meta) {
      const names = this.__g.members.map((m) => `"${m.name}"`);
      throw new Error(`this group has no body "${name}"; its bodies are ${list(names)}.`);
    }
    const extracted = new Shape(
      ([groupId]) => ({ op: "group_member", group: groupId, name }),
      [this.__g.node],
    );
    // Keep refuseMarkedMaterial from falsely treating the group's other marked
    // bodies as fused into this extracted member (each member's own source is
    // checked separately by build()).
    extracted.__s.firstCutter = 0;
    extracted.__s.symbolicFrame = true;
    extracted.__s.kernelAnchors = { ...meta.kernelAnchors };
    if (meta.reference) extracted.reference();
    if (meta.printedUp) extracted.__s.printUp = [...meta.printedUp];
    if (meta.made) extracted.__s.process = { ...meta.made };
    if (meta.bought) extracted.__s.purchase = meta.bought;
    return extracted;
  }

  /** Every body in this group as `{ [name]: Shape }` at its current transformed position. */
  bodies(): Record<string, Shape> {
    const out: Record<string, Shape> = {};
    for (const m of this.__g.members) {
      out[m.name] = this.body(m.name);
    }
    return out;
  }
}

const SINGLE_SOLID_TRAPS: [string, string][] = [
  ["fillet", "filleted"],
  ["chamfer", "chamfered"],
  ["shell", "shelled"],
  ["offset", "offset"],
  ["cut", "cut"],
  ["edges", "edge-selected"],
  ["faces", "face-selected"],
  ["vertices", "vertex-selected"],
  ["splitAt", "split"],
  ["piece", "piece-selected"],
  ["pieces", "split into pieces"],
  ["bridgeHoles", "bridge-holed"],
  ["teardropHoles", "teardrop-holed"],
  ["thicken", "thickened"],
  ["trim", "trimmed"],
];

const singleSolidRefusalProto: Record<string, (this: Group) => never> = {};
for (const [method, verb] of SINGLE_SOLID_TRAPS) {
  singleSolidRefusalProto[method] = function (this: Group): never {
    const names = this.__g.members.map((m) => m.name);
    const first = names[0] ?? "body";
    throw new Error(
      `group (${names.join(", ")}) contains multiple bodies and cannot be ${verb} as one solid; ` +
        `pick a body with .body(${JSON.stringify(first)}).${method}(...) or transform the group instead.`,
    );
  };
}
Object.setPrototypeOf(Group.prototype, singleSolidRefusalProto);

/**
 * Bundle named shapes (or nested groups) into one composable multi-body
 * {@link Group} that moves, rotates, places (`.in()`), anchors, and mates as a
 * single unit while keeping every body unfused.
 *
 * - Each body keeps its name, material, and `.bought()` / `.made()` / `.printedUp()` / `.reference()` mark.
 * - Return it directly (`return board`) or under a key (`return { shell, board }`) to group its members in the UI and checks.
 * - Extract one transformed body with `board.body("usb")` to cut clearance or inspect faces.
 *
 * @example
 *     const pcb = box(40, 25, 1.6).material({ color: "#1d6f42" }).bought("PCB");
 *     const usb = box(9, 7.5, 3.2).at(16, 0, 2.4).material({ color: "#b8bec8" }).bought("USB-C");
 *     const board = group({ pcb, usb }).in(frame(0, 0, 10), "bottom");
 *     return { base: box(50, 35, 4).at(0, 0, 2), board };
 */
export function group(
  bodies: Record<string, Shape | Group | PrintedTogether | Record<string, unknown>>,
): Group {
  if (!isPlainObject(bodies)) {
    throw new Error(`group takes an object naming each body, e.g. group({ pcb, usb }); got ${describeArgument(bodies)}.`);
  }
  const collected: { meta: GroupMemberMeta; prepared: Shape }[] = [];
  collectMembers(bodies, [], collected);
  if (collected.length === 0) {
    throw new Error("group needs at least one body: group({ pcb, usb }).");
  }
  const seen = new Set<string>();
  for (const { meta } of collected) {
    if (seen.has(meta.name)) {
      throw new Error(`two bodies in group() are both named "${meta.name}"; give each body its own name.`);
    }
    seen.add(meta.name);
  }
  const metas = collected.map((c) => c.meta);
  const preparedShapes = collected.map((c) => c.prepared);
  const node = new Shape(
    (kids) => ({
      op: "group",
      bodies: metas.map((meta, i) => ({
        name: meta.name,
        child: kids[i],
        ...memberMarksNode(meta),
      })),
    }),
    preparedShapes,
  );
  node.__s.firstCutter = 0;
  node.__s.symbolicFrame = true;
  node.__s.kernelAnchors = mergeMemberAnchors(metas.map((m) => m.kernelAnchors));
  return new Group(node, metas);
}

/** @internal Helper used by `primitives.ts` and `build.ts` to format a clear refusal for a Group. */
function refuseGroupAsSolid(g: Group, opName: string): Error {
  const names = g.__g.members.map((m) => m.name);
  const first = names[0] ?? "body";
  return new Error(
    `${opName} takes single solids, and this argument is a multi-body group (${names.join(", ")}); ` +
      `pick a body with .body(${JSON.stringify(first)}) or transform the group instead.`,
  );
}

/** @internal Read a group's member metadata for `build.ts`. */
function groupMembersOf(g: Group): readonly GroupMemberMeta[] {
  return g.__g.members;
}

export { type GroupMemberMeta, groupMembersOf, refuseGroupAsSolid };
