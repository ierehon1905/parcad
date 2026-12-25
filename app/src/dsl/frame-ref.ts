import { isObject } from "../selectors";
import {
  Frame,
  WORLD_SITE,
  anchorSides,
  anchorsInWorld,
  dot3,
  makeSymbolicFrame,
  symbolicRefOf,
  type FrameAxis,
  type FrameLine,
  type LocalAnchor,
} from "./frames";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { cross3, unit3 } from "./text-layout";
import {
  type AxisDirection,
  type EdgeExpectation,
  type FaceSelector,
} from "./types";

type SideAlign = "origin" | "min" | "max" | "center";
type KernelAnchorStatus = "live" | "ambiguous" | "skewed";
type VisitShape = (s: Shape) => number;

type SymbolicDirectionRef =
  | AxisDirection
  | [number, number, number]
  | { frame: FrameRefAst; axis: AxisDirection };

type OverTargetAst = [number, number, number] | FrameRefAst;

type FrameAimAst = {
  target: OverTargetAst;
  away?: boolean;
  up?: SymbolicDirectionRef;
};

type FrameRefAst =
  | {
      kind: "world";
      origin: [number, number, number];
      x: [number, number, number];
      y: [number, number, number];
      z: [number, number, number];
    }
  | {
      kind: "of_face";
      shape: Shape;
      selector: FaceSelector;
      expect?: EdgeExpectation;
    }
  | {
      kind: "anchor";
      shape: Shape;
      name: string;
    }
  | {
      kind: "shape_frame";
      shape: Shape;
    }
  | {
      kind: "transform";
      base: FrameRefAst;
      at?: [number, number, number];
      edge?: FrameAxis;
      tilt?: { degrees: number; toward: FrameAxis };
      turn?: number;
      flip?: boolean;
      over?: OverTargetAst;
      facing?: SymbolicDirectionRef;
      aim?: FrameAimAst;
      reach?: { axis: FrameLine; coordinate: FrameLine; value: number };
    };

type PlacementAnchorAst =
  | { kind: "origin" }
  | { kind: "box_sides"; x: SideAlign; y: SideAlign; z: SideAlign }
  | { kind: "mate_frame"; frame: FrameRefAst; gap?: number; turn?: number; flush?: boolean };

const SYMBOLIC_FRAME_KINDS = new Set([
  "world",
  "of_face",
  "anchor",
  "shape_frame",
  "transform",
]);

function isFrameRefAst(value: unknown): value is FrameRefAst {
  return isObject(value) && typeof value.kind === "string" && SYMBOLIC_FRAME_KINDS.has(value.kind);
}

/** Whether a symbolic FrameRef still carries a face boundary for `.edge(side)`. */
function hasFaceProvenance(ref: FrameRefAst): boolean {
  if (ref.kind === "of_face") return true;
  if (ref.kind === "transform") {
    if (ref.tilt !== undefined || ref.facing !== undefined || ref.aim !== undefined) return false;
    return hasFaceProvenance(ref.base);
  }
  return false;
}

function symbolicRefusal(what: string): Error {
  return new Error(
    `${what} reads coordinates synchronously in JS, and this frame comes from a shape whose exact geometry is resolved in the kernel ` +
      `(a post-boolean face, kernel anchor, or placed shape's frame). Pass the frame directly to .in(), .mate(), .anchor(), .at(), ` +
      `.edge(), .tilt(), .turn(), .flip(), .over(), .facing(), .toward(), .awayFrom(), .reach(), or a selector's in: frame instead.`,
  );
}

function frameToAst(frame: Frame): FrameRefAst {
  const sym = symbolicRefOf(frame);
  if (sym) return sym;
  return {
    kind: "world",
    origin: [...frame.origin],
    x: [...frame.x],
    y: [...frame.y],
    z: [...frame.z],
  };
}

function sideToAlign(side: number): SideAlign {
  if (side < 0) return "min";
  if (side > 0) return "max";
  if (Number.isNaN(side)) return "center";
  return "origin";
}

function anchorStringToAst(anchor: unknown): PlacementAnchorAst {
  const sides = anchorSides(anchor);
  if (typeof sides === "string") {
    throw new Error(`in's anchor: ${sides}. Got .in(frame, ${describeArgument(anchor)}).`);
  }
  return {
    kind: "box_sides",
    x: sideToAlign(sides[0]),
    y: sideToAlign(sides[1]),
    z: sideToAlign(sides[2]),
  };
}

function serializeDirectionRef(dir: SymbolicDirectionRef, visit: VisitShape): unknown {
  if (isObject(dir)) {
    return { frame: serializeFrameRef(dir.frame, visit), axis: dir.axis };
  }
  return Array.isArray(dir) ? [...dir] : dir;
}

function serializeFrameRef(ref: FrameRefAst, visit: VisitShape): Record<string, unknown> {
  switch (ref.kind) {
    case "world":
      return {
        kind: "world",
        origin: [...ref.origin],
        x: [...ref.x],
        y: [...ref.y],
        z: [...ref.z],
      };
    case "of_face":
      return {
        kind: "of_face",
        shape: visit(ref.shape),
        selector: serializeSelectorValue(ref.selector, visit),
        ...(ref.expect ? { expect: ref.expect } : {}),
      };
    case "anchor":
      return {
        kind: "anchor",
        shape: visit(ref.shape),
        name: ref.name,
      };
    case "shape_frame":
      return {
        kind: "shape_frame",
        shape: visit(ref.shape),
      };
    case "transform": {
      const out: Record<string, unknown> = {
        kind: "transform",
        base: serializeFrameRef(ref.base, visit),
      };
      if (ref.at !== undefined) out.at = [...ref.at];
      if (ref.edge !== undefined) out.edge = ref.edge;
      if (ref.tilt !== undefined) out.tilt = { degrees: ref.tilt.degrees, toward: ref.tilt.toward };
      if (ref.turn !== undefined) out.turn = ref.turn;
      if (ref.flip !== undefined) out.flip = ref.flip;
      if (ref.over !== undefined) {
        out.over = Array.isArray(ref.over) ? [...ref.over] : serializeFrameRef(ref.over, visit);
      }
      if (ref.facing !== undefined) {
        out.facing = serializeDirectionRef(ref.facing, visit);
      }
      if (ref.aim !== undefined) {
        const aimOut: Record<string, unknown> = {
          target: Array.isArray(ref.aim.target) ? [...ref.aim.target] : serializeFrameRef(ref.aim.target, visit),
        };
        if (ref.aim.away) aimOut.away = true;
        if (ref.aim.up !== undefined) aimOut.up = serializeDirectionRef(ref.aim.up, visit);
        out.aim = aimOut;
      }
      if (ref.reach !== undefined) out.reach = { ...ref.reach };
      return out;
    }
  }
}

function serializePlacementAnchor(anchor: PlacementAnchorAst, visit: VisitShape): Record<string, unknown> {
  if (anchor.kind === "origin") return { kind: "origin" };
  if (anchor.kind === "box_sides") return { kind: "box_sides", x: anchor.x, y: anchor.y, z: anchor.z };
  const out: Record<string, unknown> = { kind: "mate_frame", frame: serializeFrameRef(anchor.frame, visit) };
  if (anchor.gap !== undefined && anchor.gap !== 0) out.gap = anchor.gap;
  if (anchor.turn !== undefined && anchor.turn !== 0) out.turn = anchor.turn;
  if (anchor.flush) out.flush = true;
  return out;
}

/** Recursively serialize any symbolic Frame or FrameRefAst inside a selector value. */
function serializeSelectorValue(value: unknown, visit: VisitShape): unknown {
  if (value instanceof Frame) {
    const sym = symbolicRefOf(value);
    return sym
      ? serializeFrameRef(sym, visit)
      : { origin: [...value.origin], x: [...value.x], y: [...value.y], z: [...value.z] };
  }
  if (isFrameRefAst(value)) return serializeFrameRef(value, visit);
  if (Array.isArray(value)) return value.map((item) => serializeSelectorValue(item, visit));
  if (isObject(value)) {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      if (v !== undefined) out[k] = serializeSelectorValue(v, visit);
    }
    return out;
  }
  return value;
}

/** Detect whether a serialized selector JSON object references any symbolic FrameRef. */
function selectorHasSymbolicFrame(value: unknown): boolean {
  if (!isObject(value)) return false;
  if (isObject(value.in) && typeof value.in.kind === "string") return true;
  if (isObject(value.at) && isObject(value.at.frame) && typeof value.at.frame.kind === "string") return true;
  if (isObject(value.facing) && isObject(value.facing.frame) && typeof value.facing.frame.kind === "string") return true;
  if (isObject(value.parallel) && isObject(value.parallel.frame) && typeof value.parallel.frame.kind === "string") return true;
  if (isObject(value.not) && selectorHasSymbolicFrame(value.not)) return true;
  if (Array.isArray(value.any) && value.any.some(selectorHasSymbolicFrame)) return true;
  if (isObject(value.faces) && selectorHasSymbolicFrame(value.faces)) return true;
  if (isObject(value.edges) && selectorHasSymbolicFrame(value.edges)) return true;
  return false;
}

/** Detect whether any serialized JSON value contains a `FrameRef::Transform` with `aim`. */
function frameRefHasAim(value: unknown): boolean {
  if (Array.isArray(value)) return value.some(frameRefHasAim);
  if (!isObject(value)) return false;
  if (value.kind === "transform" && value.aim !== undefined) return true;
  return Object.values(value).some(frameRefHasAim);
}

function localAnchorToWorldFrame(a: LocalAnchor): Record<string, unknown> | undefined {
  const x = unit3(a.x);
  const y = unit3(a.y);
  const z = unit3(a.z);
  if (Math.abs(dot3(x, y)) > 1e-6 || Math.abs(dot3(y, z)) > 1e-6 || Math.abs(dot3(z, x)) > 1e-6) {
    return undefined;
  }
  return {
    kind: "world",
    origin: [...a.origin],
    x,
    y: cross3(z, x),
    z,
  };
}

/**
 * Materialize any numeric JS anchors on `self` into `define_anchor` wrapper
 * nodes (without mutating `self`) before `self` enters `Op::Place`, and return
 * the resulting wrapper shape plus the combined kernel-anchor status map.
 */
function prepareForPlace(self: Shape): { child: Shape; kernelAnchors: Record<string, KernelAnchorStatus> } {
  const kernelAnchors: Record<string, KernelAnchorStatus> = { ...self.__s.kernelAnchors };
  let child = self;
  const world = anchorsInWorld(self.__s.site);
  if (world) {
    for (const [name, copies] of Object.entries(world)) {
      if (Object.prototype.hasOwnProperty.call(kernelAnchors, name)) continue;
      if (copies.length > 1) {
        kernelAnchors[name] = "ambiguous";
        continue;
      }
      const worldFrame = localAnchorToWorldFrame(copies[0]);
      if (!worldFrame) {
        kernelAnchors[name] = "skewed";
        continue;
      }
      kernelAnchors[name] = "live";
      const prev = child;
      child = new Shape(([c]) => ({ op: "define_anchor", child: c, name, frame: worldFrame }), [prev]);
    }
  }
  return { child, kernelAnchors };
}

/** Emit `Op::Place` for `shape.in(frame, anchor?)` when symbolic or without a JS hull. */
function placeShapeIn(self: Shape, frame: Frame, anchor?: string): Shape {
  const targetAst = frameToAst(frame);
  const anchorAst: PlacementAnchorAst = anchor === undefined ? { kind: "origin" } : anchorStringToAst(anchor);
  const { child, kernelAnchors } = prepareForPlace(self);
  const placed = new Shape(
    ([childId], visit) => ({
      op: "place",
      child: childId,
      target: serializeFrameRef(targetAst, visit),
      anchor: serializePlacementAnchor(anchorAst, visit),
    }),
    [child],
  );
  placed.__s.site = { ...WORLD_SITE, made: self.__s.site.made };
  placed.__s.symbolicFrame = true;
  placed.__s.kernelAnchors = kernelAnchors;
  return placed;
}

/** Emit `Op::Place` with `MateFrame` for `shape.mate(mine, target, options?)` when either frame is symbolic. */
function mateShapeSymbolic(
  self: Shape,
  mine: Frame,
  target: Frame,
  opts?: { gap: number; turn: number; flush: boolean },
): Shape {
  const targetAst = frameToAst(target);
  const mineAst = frameToAst(mine);
  const { child, kernelAnchors } = prepareForPlace(self);
  const anchorAst: PlacementAnchorAst = {
    kind: "mate_frame",
    frame: mineAst,
    ...(opts?.gap ? { gap: opts.gap } : {}),
    ...(opts?.turn ? { turn: opts.turn } : {}),
    ...(opts?.flush ? { flush: true } : {}),
  };
  const placed = new Shape(
    ([childId], visit) => ({
      op: "place",
      child: childId,
      target: serializeFrameRef(targetAst, visit),
      anchor: serializePlacementAnchor(anchorAst, visit),
    }),
    [child],
  );
  placed.__s.site = { ...WORLD_SITE, made: self.__s.site.made };
  placed.__s.symbolicFrame = true;
  placed.__s.kernelAnchors = kernelAnchors;
  return placed;
}

/** Record a symbolic or kernel-space anchor declaration on `self` in place. */
function declareKernelAnchor(self: Shape, name: string, frame: Frame): Shape {
  self.__s.definedKernelAnchors.push({ name, frame });
  self.__s.kernelAnchors[name] = "live";
  if (self.__s.site.anchors && Object.prototype.hasOwnProperty.call(self.__s.site.anchors, name)) {
    const rest = { ...self.__s.site.anchors };
    delete rest[name];
    self.__s.site = { ...self.__s.site, anchors: Object.keys(rest).length ? rest : undefined };
  }
  return self;
}

/** Read a kernel-carried anchor on `self` as a symbolic `FrameRef::Anchor`. */
function readKernelAnchor(self: Shape, name: string, status: KernelAnchorStatus): Frame {
  if (status === "ambiguous") {
    throw new Error(
      `"${name}" is an anchor of more than one of the shapes this one is made of, so which one is meant is not known. ` +
        `Read it from one of them before they are joined, or declare it on each copy under a name of its own.`,
    );
  }
  if (status === "skewed") {
    throw new Error(
      `anchor "${name}" was stretched by a scale with unequal factors, and its axes are no longer square to each other. ` +
        `Read it before the scale, or scale by one factor: .scale(2).`,
    );
  }
  return makeSymbolicFrame({ kind: "anchor", shape: self, name });
}

/** Merge kernel anchor status maps across union/intersection operands. */
function mergeKernelAnchors(shape: Shape, parts: Shape[]): void {
  const merged: Record<string, KernelAnchorStatus> = { ...shape.__s.kernelAnchors };
  for (const part of parts) {
    for (const [name, status] of Object.entries(part.__s.kernelAnchors)) {
      if (merged[name] === "ambiguous" || status === "ambiguous") {
        merged[name] = "ambiguous";
      } else if (merged[name] === "skewed" || status === "skewed") {
        merged[name] = "skewed";
      } else {
        merged[name] = "live";
      }
    }
  }
  // If a name exists in both numeric anchors and kernel anchors across different
  // operands, the numeric copy and kernel copy collide.
  if (shape.__s.site.anchors) {
    let changed = false;
    const numeric = { ...shape.__s.site.anchors };
    for (const name of Object.keys(merged)) {
      if (Object.prototype.hasOwnProperty.call(numeric, name)) {
        delete numeric[name];
        merged[name] = "ambiguous";
        changed = true;
      }
    }
    if (changed) {
      shape.__s.site = { ...shape.__s.site, anchors: Object.keys(numeric).length ? numeric : undefined };
    }
  }
  shape.__s.kernelAnchors = merged;
}

/** Rename kernel anchors on a `repeat()` copy by wrapping in `define_anchor` nodes. */
function numberKernelAnchors(copy: Shape, index: number): Shape {
  const entries = Object.entries(copy.__s.kernelAnchors);
  if (entries.length === 0) return copy;
  let current = copy;
  const renamed: Record<string, KernelAnchorStatus> = {};
  for (const [name, status] of entries) {
    const newName = `${name}-${index}`;
    renamed[newName] = status;
    if (status === "live") {
      const prev = current;
      const source = copy;
      current = new Shape(
        ([childId], visit) => ({
          op: "define_anchor",
          child: childId,
          name: newName,
          frame: { kind: "anchor", shape: visit(source), name },
        }),
        [prev],
      );
      current.__s.site = prev.__s.site;
      current.__s.symbolicFrame = prev.__s.symbolicFrame;
    }
  }
  current.__s.kernelAnchors = renamed;
  return current;
}

export {
  type FrameAimAst,
  type FrameRefAst,
  type KernelAnchorStatus,
  type OverTargetAst,
  type PlacementAnchorAst,
  type SideAlign,
  type SymbolicDirectionRef,
  type VisitShape,
  anchorStringToAst,
  declareKernelAnchor,
  frameRefHasAim,
  frameToAst,
  hasFaceProvenance,
  isFrameRefAst,
  mateShapeSymbolic,
  mergeKernelAnchors,
  numberKernelAnchors,
  placeShapeIn,
  prepareForPlace,
  readKernelAnchor,
  selectorHasSymbolicFrame,
  serializeFrameRef,
  serializePlacementAnchor,
  serializeSelectorValue,
  symbolicRefusal,
};
