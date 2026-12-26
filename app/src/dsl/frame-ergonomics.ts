import { isObject } from "../selectors";
import {
  type SymbolicDirectionRef,
  frameToAst,
  serializeSelectorValue,
} from "./frame-ref";
import {
  FACE_WORDS,
  Frame,
  add3,
  axisNamed,
  column,
  faceFrame,
  isLocalFrame,
  isPoint,
  makeSymbolicFrame,
  mulMV,
  sub3,
  symbolicRefOf,
  times3,
  type M3,
} from "./frames";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { DEG, cross3, orient, type V3, unit3 } from "./text-layout";
import { type AimOptions, type AxisDirection, type PieceQuery } from "./types";

const SIGNED_AXES = new Set<string>(["+x", "-x", "+y", "-y", "+z", "-z"]);

interface ParsedDirection {
  numeric?: V3;
  ast: SymbolicDirectionRef;
  isSymbolic: boolean;
}

function parseDirectionInput(value: unknown, where: string): ParsedDirection {
  if (typeof value === "string") {
    const word = FACE_WORDS[value] ?? value;
    const axis = axisNamed(word);
    if (axis) {
      return { numeric: axis, ast: word as AxisDirection, isSymbolic: false };
    }
    throw new Error(`${where} takes a direction ("+x", "-z", "top", [x, y, z], or { frame, axis }); got ${describeArgument(value)}.`);
  }
  if (Array.isArray(value) && value.length === 3 && value.every((n) => typeof n === "number" && Number.isFinite(n))) {
    const len = Math.hypot(value[0], value[1], value[2]);
    if (len <= 1e-9) {
      throw new Error(`${where} direction vector [0, 0, 0] has zero length; pass a non-zero direction.`);
    }
    const u = unit3(value as V3);
    return { numeric: u, ast: u, isSymbolic: false };
  }
  if (isObject(value) && value.frame instanceof Frame && typeof value.axis === "string") {
    const keys = Object.keys(value).filter((k) => k !== "frame" && k !== "axis");
    if (keys.length > 0) {
      throw new Error(`${where} frame direction has unknown key ${keys.map((k) => JSON.stringify(k)).join(", ")}; expected { frame, axis }.`);
    }
    const axisWord = FACE_WORDS[value.axis] ?? value.axis;
    if (!SIGNED_AXES.has(axisWord)) {
      throw new Error(`${where} frame direction axis must be "+x", "-x", "+y", "-y", "+z", or "-z"; got ${describeArgument(value.axis)}.`);
    }
    const axis = axisWord as AxisDirection;
    const f = value.frame;
    const sym = symbolicRefOf(f);
    if (sym) {
      return { ast: { frame: sym, axis }, isSymbolic: true };
    }
    const sign = axis[0] === "+" ? 1 : -1;
    const vec = axis[1] === "x" ? f.x : axis[1] === "y" ? f.y : f.z;
    const u = times3(vec, sign);
    return { numeric: u, ast: u, isSymbolic: false };
  }
  if (isObject(value) && isLocalFrame(value.frame)) {
    throw new Error(`${where} takes a world Frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local).`);
  }
  throw new Error(`${where} takes a direction ("+x", "-z", "top", [x, y, z], or { frame, axis }); got ${describeArgument(value)}.`);
}

/** Implementation for `Frame.toward` and `Frame.awayFrom` (numeric fast-path + symbolic `FrameRef::Transform`). */
function aimFrame(
  self: Frame,
  target: [number, number, number] | Frame,
  options: AimOptions | undefined,
  away: boolean,
): Frame {
  const method = away ? "awayFrom" : "toward";
  if (isLocalFrame(target)) {
    throw new Error(
      `${method} takes a world point [x, y, z] or a world frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local).`,
    );
  }
  const targetIsFrame = target instanceof Frame;
  if (!targetIsFrame && !isPoint(target)) {
    throw new Error(
      `${method} takes a world point [x, y, z] or another frame: a.toward(b) or a.toward([10, 0, 5]). Got .${method}(${describeArgument(target)}).`,
    );
  }
  let parsedUp: ParsedDirection | undefined;
  if (options !== undefined) {
    if (!isObject(options) || options instanceof Frame || options instanceof Shape) {
      throw new Error(`${method} options must be an object { up? }; got ${describeArgument(options)}.`);
    }
    const extra = Object.keys(options).filter((k) => k !== "up");
    if (extra.length > 0) {
      throw new Error(`${method} options have no key ${extra.map((k) => JSON.stringify(k)).join(", ")}; the only option is up.`);
    }
    if (options.up !== undefined) {
      parsedUp = parseDirectionInput(options.up, `${method}'s up`);
    }
  }

  const selfSym = symbolicRefOf(self);
  const targetSym = targetIsFrame ? symbolicRefOf(target) : undefined;
  if (selfSym || targetSym || parsedUp?.isSymbolic) {
    return makeSymbolicFrame({
      kind: "transform",
      base: frameToAst(self),
      aim: {
        target: targetIsFrame ? frameToAst(target) : [...target],
        ...(away ? { away: true } : {}),
        ...(parsedUp ? { up: parsedUp.ast } : {}),
      },
    });
  }

  const origin = self.origin;
  const pt = targetIsFrame ? target.origin : target;
  const delta = away ? sub3(origin, pt) : sub3(pt, origin);
  const dist = Math.hypot(delta[0], delta[1], delta[2]);
  if (dist <= 1e-9) {
    throw new Error(
      `${method}(): target coincides with this frame's origin ([${origin.map((n) => Number(n.toFixed(3)) + 0).join(", ")}]); aim at a distinct point or frame.`,
    );
  }
  const z = unit3(delta);
  if (parsedUp?.numeric) {
    const u = parsedUp.numeric;
    const across = cross3(u, z);
    if (Math.hypot(across[0], across[1], across[2]) < 1e-9) {
      throw new Error(
        `${method}(): up direction is parallel to the aim axis; pass an up direction not collinear with the aim direction.`,
      );
    }
    const x = unit3(across);
    return new Frame(origin, x, cross3(z, x), z);
  }
  return faceFrame(origin, z);
}

interface ResolvedMateOptions {
  gap: number;
  turn: number;
  flush: boolean;
}

function parseMateOptions(options: unknown, call: string): ResolvedMateOptions {
  if (options === undefined) return { gap: 0, turn: 0, flush: false };
  if (!isObject(options) || options instanceof Frame || options instanceof Shape) {
    throw new Error(`${call} options must be an object { gap?, turn?, flush? }; got ${describeArgument(options)}.`);
  }
  const extra = Object.keys(options).filter((k) => k !== "gap" && k !== "turn" && k !== "flush");
  if (extra.length > 0) {
    throw new Error(
      `${call} options have no key ${extra.map((k) => JSON.stringify(k)).join(", ")}; they are gap (mm), turn (degrees), and flush (boolean).`,
    );
  }
  const gap = options.gap ?? 0;
  const turn = options.turn ?? 0;
  const flush = options.flush ?? false;
  if (typeof gap !== "number" || !Number.isFinite(gap)) {
    throw new Error(`${call}'s gap must be a finite distance in mm; got ${describeArgument(gap)}.`);
  }
  if (typeof turn !== "number" || !Number.isFinite(turn)) {
    throw new Error(`${call}'s turn must be a finite angle in degrees; got ${describeArgument(turn)}.`);
  }
  if (typeof flush !== "boolean") {
    throw new Error(`${call}'s flush must be true or false; got ${describeArgument(flush)}.`);
  }
  return { gap, turn, flush };
}

/** Numeric fast-path for `Shape.mate(mine, target, options)` matching OCCT `compute_place_rigid`. */
function mateFrameEager(self: Shape, mine: Frame, target: Frame, opts: ResolvedMateOptions): Shape {
  const c = Math.cos(opts.turn * DEG);
  const s = Math.sin(opts.turn * DEG);
  const tx = add3(times3(target.x, c), times3(target.y, s));
  const ty = sub3(times3(target.y, c), times3(target.x, s));
  const dstOrigin = add3(target.origin, times3(target.z, opts.gap));
  const dstY = opts.flush ? ty : times3(ty, -1);
  const dstZ = opts.flush ? target.z : times3(target.z, -1);
  const R: M3 = [0, 1, 2].map((i) =>
    [0, 1, 2].map((j) => tx[i] * mine.x[j] + dstY[i] * mine.y[j] + dstZ[i] * mine.z[j]),
  ) as M3;
  const [dx, dy, dz] = sub3(dstOrigin, mulMV(R, mine.origin));
  return orient(self, column(R, 0), column(R, 1), column(R, 2)).at(dx, dy, dz);
}

function normalizePieceQuery(query: unknown): Record<string, unknown> {
  if (!isObject(query) || query instanceof Frame || query instanceof Shape) {
    throw new Error(
      `piece takes a selector object { at?, in?, size?, nearest? }, e.g. under.piece({ at: "+x" }) or under.piece({ size: "largest" }). Got .piece(${describeArgument(query)}).`,
    );
  }
  const extra = Object.keys(query).filter((k) => !["at", "in", "size", "nearest"].includes(k));
  if (extra.length > 0) {
    throw new Error(
      `piece selector has no key ${extra.map((k) => JSON.stringify(k)).join(", ")}; its keys are at, in, size ("largest" | "smallest"), and nearest ([x, y, z]).`,
    );
  }
  const out: Record<string, unknown> = {};
  if (query.at !== undefined) {
    out.at = parseDirectionInput(query.at, "piece's at").ast;
  }
  if (query.in !== undefined) {
    if (isLocalFrame(query.in)) {
      throw new Error(
        `piece's in takes a world Frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local).`,
      );
    }
    if (!(query.in instanceof Frame)) {
      throw new Error(`piece's in takes a Frame; got ${describeArgument(query.in)}.`);
    }
    const sym = symbolicRefOf(query.in);
    out.in = sym
      ? sym
      : { origin: [...query.in.origin], x: [...query.in.x], y: [...query.in.y], z: [...query.in.z] };
  }
  if (query.size !== undefined) {
    if (query.size !== "largest" && query.size !== "smallest") {
      throw new Error(`piece's size must be "largest" or "smallest"; got ${describeArgument(query.size)}.`);
    }
    out.size = query.size;
  }
  if (query.nearest !== undefined) {
    if (!isPoint(query.nearest)) {
      throw new Error(`piece's nearest must be three finite coordinates [x, y, z] in mm; got ${describeArgument(query.nearest)}.`);
    }
    out.nearest = [...query.nearest];
  }
  if (out.at === undefined && out.size === undefined && out.nearest === undefined) {
    throw new Error(
      `piece selector is empty; specify at ("+x", "-z", [x, y, z]), size ("largest" | "smallest"), or nearest ([x, y, z]).`,
    );
  }
  return out;
}

function shape_piece(self: Shape, query: PieceQuery): Shape {
  const normalized = normalizePieceQuery(query);
  const piece = new Shape(
    ([child], visit) => ({ op: "select_body", child, selector: serializeSelectorValue(normalized, visit) }),
    [self],
  );
  piece.__s.printUp = self.__s.printUp;
  piece.__s.steppedUp = self.__s.steppedUp;
  piece.__s.steppedBy = self.__s.steppedBy;
  return piece;
}

export {
  type ResolvedMateOptions,
  aimFrame,
  mateFrameEager,
  parseMateOptions,
  shape_piece,
};
