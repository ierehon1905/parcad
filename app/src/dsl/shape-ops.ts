import { isObject, list } from "../selectors";
import { type Process } from "./brief";
import { printTrickTags, type PrintAxis } from "./build";
import { mateFrameEager, parseMateOptions, shape_piece } from "./frame-ergonomics";
import { type KernelAnchorStatus, declareKernelAnchor, mateShapeSymbolic, placeShapeIn, readKernelAnchor, serializeSelectorValue } from "./frame-ref";
import { ANCHOR_NAME, CARRYING_OPS, DROPPING_OPS, FACE_WORDS, Frame, MOVES_SURFACES, add3, anchorSides, anchorsInWorld, anchorsOwnTo, axisNamed, byNearness, column, dot3, faceFrame, hullReach, inverse3, isLocalFrame, isPoint, makeSymbolicFrame, moveHull, moveSite, mulMV, outlineOf, reflectionMatrix, rotationMatrix, sub3, symbolicRefOf, times3, type FaceDirection, type LocalAnchor, type M3, type Site } from "./frames";
import { type Group } from "./group";
import { type ImportedPart } from "./imports";
import { requireSizes, split } from "./primitives";
import { loosePins, markedOnTheCut, vector } from "./joints";
import { markOf, pinsOf, seamOf } from "./seams";
import { FaceSelection, assertChamferOptions, assertEdgeExpectation, assertFilletOptions, assertTreatmentSelector, assertVertexSelector, axisVector, chamferFields, describeArgument, faceSelectionData, fullHex, isChamferOptions, normalizeFaceSelector, sizeFirst, treatmentSource } from "./selections";
import { trimBy, type TrimKeep } from "./surfaces";
import { type PathPoint } from "./sweeps";
import { cross3, orient, type V3, unit3 } from "./text-layout";
import { type AxisDirection, type BoolOptions, type ChamferOptions, type EdgeExpectation, type EdgeSelector, type Emit, type Expectable, type FilletOptions, type MateOptions, type Material, type ShellOptions, type SplitOptions, type TreatmentCall, type Vec3, type VertexSelector } from "./types";
import { Shape } from "./shape";

/** @internal What a cut reads to refuse a hole that came out as a scrape: `HoleCutter` in crates/parcad-core/src/hole_cutter.rs. */
export interface HoleCutter {
  call: string;
  overshoot: number;
}

interface ShapeState {
  site: Site;
  readonly emit: Emit;
  readonly kids: Shape[];
  name?: string;
  readonly treatment?: TreatmentCall;
  readonly expectable?: Expectable;
  isReference: boolean;
  printUp?: [number, number, number];
  process?: Process;
  purchase?: string;
  look?: Material;
  round?: number;
  holeCutter?: HoleCutter;
  firstCutter: number;
  declared: Set<string>;
  definedKernelAnchors: { name: string; frame: Frame }[];
  kernelAnchors: Record<string, KernelAnchorStatus>;
  symbolicFrame: boolean;
  steppedUp?: [number, number, number];
  steppedBy?: string;
}

/** `from`'s node moved on by world = m · p + t, its faces carried along. Static, so a script never sees it on a shape. */
function moved(from: Shape, emit: Emit, m: M3, t: V3): Shape {
    const shape = new Shape(emit, [from]);
    shape.__s.site = moveSite(from.__s.site, m, t);
    shape.__s.kernelAnchors = { ...from.__s.kernelAnchors };
    shape.__s.symbolicFrame = from.__s.symbolicFrame;
    return shape;
  }

function upOnThePrinter(who: string, up: PrintAxis | [number, number, number]): [number, number, number] {
    const axes: Record<PrintAxis, [number, number, number]> = {
      "+x": [1, 0, 0], x: [1, 0, 0], "-x": [-1, 0, 0],
      "+y": [0, 1, 0], y: [0, 1, 0], "-y": [0, -1, 0],
      "+z": [0, 0, 1], z: [0, 0, 1], "-z": [0, 0, -1],
    };
    if (typeof up === "string" && up in axes) return axes[up];
    if (Array.isArray(up) && up.length === 3 && up.every((n) => typeof n === "number" && Number.isFinite(n))) {
      const len = Math.hypot(up[0], up[1], up[2]);
      if (len === 0) throw new Error(`${who} takes a direction with some length; [0, 0, 0] points nowhere`);
      return [up[0] / len, up[1] / len, up[2] / len];
    }
    throw new Error(
      `${who} takes the axis that points up on the printer — "+z" (as drawn), "-z", "x", "-x", "y", "-y" — or a direction [x, y, z]; got ${describeArgument(up)}`,
    );
  }

function shape_material(self: Shape, material: Material): Shape {
    const { roughness = 0.5, metalness = 0, opacity = 1, clearcoat = 0 } = material;
    for (const [name, value] of [["roughness", roughness], ["metalness", metalness], ["clearcoat", clearcoat]] as const) {
      if (!(value >= 0 && value <= 1)) {
        throw new Error(`material ${name} ${value} is outside 0 to 1`);
      }
    }
    if (!(opacity > 0 && opacity <= 1)) {
      throw new Error(`material opacity ${opacity} must be above 0 and at most 1`);
    }
    const color = fullHex("colour", material.color);
    const emissive = material.emissive === undefined ? undefined : fullHex("emissive", material.emissive);
    self.__s.look = { color, roughness, metalness, opacity, clearcoat, ...(emissive && { emissive }) };
    return self;
  }

/** What `tag`, `reference`, `printedUp`, `made`, `bought`, `material` and `anchor` set in place, carried to a shape that replaces this one. */
function carryMarks(from: Shape, to: Shape): Shape {
    to.__s.name = from.__s.name;
    to.__s.isReference = from.__s.isReference;
    to.__s.printUp = from.__s.printUp;
    to.__s.process = from.__s.process;
    to.__s.purchase = from.__s.purchase;
    to.__s.look = from.__s.look;
    to.__s.declared = new Set(from.__s.declared);
    to.__s.definedKernelAnchors = [...from.__s.definedKernelAnchors];
    to.__s.kernelAnchors = { ...from.__s.kernelAnchors };
    to.__s.symbolicFrame = from.__s.symbolicFrame;
    to.__s.site = { ...to.__s.site, anchors: anchorsOwnTo(to.__s.site, anchorsInWorld(from.__s.site)) };
    return to;
  }

function cutting(shape: Shape): Shape {
    shape.__s.firstCutter = 1;
    return shape;
  }

function shape_translate(self: Shape, x: number, y: number, z = 0): Shape {
    if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
      const given = [x, y, z].map(describeArgument).join(", ");
      throw new Error(
        `translate takes three finite distances in mm: .at(x, y, z). Got .at(${given}); an array of ` +
          `coordinates is the OpenSCAD form, and NaN is usually arithmetic on a name that is undefined.`,
      );
    }
    return moved(self, ([child]) => ({ op: "translate", child, by: { x, y, z } }), [[1, 0, 0], [0, 1, 0], [0, 0, 1]], [x, y, z]);
  }

function shape_rotate(self: Shape, axis: Vec3 | "x" | "y" | "z" | [number, number, number], degrees: number, options: { at?: [number, number, number] } | undefined, __args: unknown[]): Shape {
    const a = axisVector(axis);
    // `arguments`, not a rest parameter: the signature is what read_docs
    // shows, and a rest parameter would read as more arguments accepted.
    const givenAll = __args;
    const pivot = (options as { at?: unknown } | undefined)?.at;
    const pivotOk =
      options === undefined ||
      (isObject(options) && Object.keys(options).every((k) => k === "at") && Array.isArray(pivot) && pivot.length === 3 && pivot.every((n) => typeof n === "number" && Number.isFinite(n)));
    if (givenAll.length > 3 || !a || !Number.isFinite(degrees) || !pivotOk) {
      const given = givenAll.map(describeArgument).join(", ");
      const openscad =
        typeof options === "number" || typeof axis === "number" || (Array.isArray(axis) && degrees === undefined)
          ? " Three angles is the OpenSCAD form; here it is three calls: .rotate(\"x\", a).rotate(\"y\", b).rotate(\"z\", c)."
          : "";
      throw new Error(
        `rotate takes one axis and one angle in degrees: .rotate("z", 45), .rotate({ x: 0, y: 1, z: 1 }, 30) ` +
          `for a diagonal axis, or .rotate("x", 110, { at: [0, 30, 20] }) about an axis through a point. Got .rotate(${given}).${openscad}`,
      );
    }
    if (pivot) {
      const [px, py, pz] = pivot as [number, number, number];
      return self.translate(-px, -py, -pz).rotate(axis, degrees).translate(px, py, pz);
    }
    return moved(self, ([child]) => ({ op: "rotate", child, axis: a, degrees }), rotationMatrix([a.x, a.y, a.z], degrees), [0, 0, 0]);
  }

function shape_mirror(self: Shape, axis: Vec3 | "x" | "y" | "z", __args: unknown[]): Shape {
    const normal = axisVector(axis);
    const givenAll = __args;
    if (givenAll.length > 1 || !normal) {
      const given = givenAll.map(describeArgument).join(", ");
      throw new Error(
        `mirror takes the normal of the plane to reflect in: .mirror("x") flips X across the YZ plane, ` +
          `or .mirror({ x: 1, y: 1, z: 0 }) for a diagonal plane. Got .mirror(${given}).` +
          (givenAll.length > 1 || typeof axis === "number"
            ? " A vector of flags is the OpenSCAD form; here it is one axis name, or one normal."
            : ""),
      );
    }
    return moved(self, ([child]) => ({ op: "mirror", child, normal }), reflectionMatrix([normal.x, normal.y, normal.z]), [0, 0, 0]);
  }

function shape_scale(self: Shape, x: number, y = x, z = x): Shape {
    // Only the form is checked here; a negative factor reaches the kernel,
    // whose refusal names mirror() and is what eval/cases measures.
    if (![x, y, z].every((factor) => Number.isFinite(factor) && factor !== 0)) {
      const given = [x, y, z].map(describeArgument).join(", ");
      throw new Error(
        `scale takes one factor, or three: .scale(2) doubles the part, .scale(2, 1, 0.5) stretches it ` +
          `per axis. Got .scale(${given}). An array of factors is the OpenSCAD form, and a reflection is .mirror("x").`,
      );
    }
    return moved(self, 
      ([child]) => ({ op: "scale", child, by: { x, y, z } }),
      [
        [x, 0, 0],
        [0, y, 0],
        [0, 0, z],
      ],
      [0, 0, 0],
    );
  }

function shape_face(self: Shape, direction: FaceDirection): Frame {
    const word = typeof direction === "string" ? (FACE_WORDS[direction] ?? direction) : undefined;
    const axis = word === undefined ? undefined : axisNamed(word);
    const vector = Array.isArray(direction) && direction.length === 3 && direction.every((n) => typeof n === "number" && Number.isFinite(n)) && direction.some((n) => n !== 0)
      ? unit3(direction as V3)
      : undefined;
    const want = axis ?? vector;
    if (!want) {
      throw new Error(
        `face takes the way the face points: "+z" (or "top"), "-z", "+y", "-y" (or "front"), "+x", "-x", or a vector such as [0, -1, 1]. Got .face(${describeArgument(direction)}).`,
      );
    }
    const site = self.__s.site;
    if (!site.faces) {
      if (axis !== undefined) {
        const cardinal = word as AxisDirection;
        const axisChar = cardinal[1] as "x" | "y" | "z";
        const extreme = cardinal[0] === "+" ? "max" : "min";
        return makeSymbolicFrame({
          kind: "of_face",
          shape: self,
          selector: { facing: cardinal, at: { [axisChar]: extreme } },
        });
      }
      return makeSymbolicFrame({
        kind: "of_face",
        shape: self,
        selector: { facing: vector! },
      });
    }
    if (!site.faces.length) {
      throw new Error(`a ${site.made} has no flat face; its frame() is its centre and axes, to place a shape against it.`);
    }
    const { m, t } = site;
    const rows: M3 = [cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1])];
    const handed = Math.sign(dot3(m[0], rows[0])) || 1;
    const point = (p: V3) => add3(mulMV(m, p), t);
    const faces = site.faces.map((f) => {
      const normal = unit3(times3(mulMV(rows, f.normal), handed));
      return {
        origin: point(f.origin),
        normal,
        outline: f.outline && outlineOf(f.outline.points.map(point), f.outline.arcs.map((a) => ({ ...a, centre: point(a.centre), u: mulMV(m, a.u), v: mulMV(m, a.v) }))),
        facing: dot3(normal, want),
      };
    });
    faces.sort((a, b) => b.facing - a.facing);
    const [best, next] = faces;
    const shown = (v: V3) => `[${v.map((k) => Number(k.toFixed(3)) + 0).join(", ")}]`;
    const asked = typeof direction === "string" ? `"${direction}"` : shown(want);
    if (best.facing < 0.5) {
      throw new Error(
        `no flat face of this ${site.made} points within 60° of ${asked}; its flat faces point ${faces.map((f) => shown(f.normal)).join(", ")}. Ask for one of those, or a vector near it.`,
      );
    }
    if (next && best.facing - next.facing < 1e-9) {
      throw new Error(
        `two faces of this ${site.made} point ${asked} equally, ${shown(best.normal)} and ${shown(next.normal)}: name one by its own direction, .face(${shown(best.normal)}).`,
      );
    }
    return faceFrame(best.origin, best.normal, best.outline);
  }

function shape_frame(self: Shape): Frame {
    if (self.__s.symbolicFrame) return makeSymbolicFrame({ kind: "shape_frame", shape: self });
    const { m, t } = self.__s.site;
    const z = unit3(column(m, 2));
    const x0 = column(m, 0);
    const x = unit3(sub3(x0, times3(z, dot3(x0, z))));
    return new Frame(t, x, cross3(z, x), z);
  }

function shape_in(self: Shape, frame: Frame, anchor?: string): Shape {
    if (isLocalFrame(frame)) {
      throw new Error(
        `in takes a frame in world mm, and this is one frame read in another's coordinates, what toLocal returns: placed by local numbers, the shape would land somewhere else. ` +
          `Place in the frame itself (shape.in(key.frame())), or make it a frame again with the frame it was read in: shape.in(deck.toWorld(local)).`,
      );
    }
    if (!(frame instanceof Frame)) {
      throw new Error(
        `in takes a frame: shape.in(base.face("+z")), shape.in(rod.frame()) or shape.in(frame(0, 0, 10).tilt(15, "+y")). Got .in(${describeArgument(frame)}).`,
      );
    }
    const named = typeof anchor === "string" && typeof anchorSides(anchor) === "string" && Shape.anchorNamesOf(self).includes(anchor);
    if (named) {
      throw new Error(
        `in's anchor names sides of the shape's box, and "${anchor}" is a frame this shape names: to put that frame on this one, facing it, ` +
          `write shape.mate(shape.anchor(${JSON.stringify(anchor)}), frame).`,
      );
    }
    if (symbolicRefOf(frame) || (anchor !== undefined && !self.__s.site.hull)) {
      return placeShapeIn(self, frame, anchor);
    }
    const a = anchor === undefined ? ([0, 0, 0] as V3) : anchorPoint(self, anchor);
    const [x, y, z] = sub3(frame.origin, add3(add3(times3(frame.x, a[0]), times3(frame.y, a[1])), times3(frame.z, a[2])));
    return orient(self, frame.x, frame.y, frame.z).at(x, y, z);
  }

function shape_anchor(self: Shape, name: string, frame?: Frame, ...rest: unknown[]): Frame | Shape {
    const call = `.anchor(${[name, frame, ...rest].filter((v, i) => i === 0 || v !== undefined).map((v) => (v instanceof Frame ? "a frame" : describeArgument(v))).join(", ")})`;
    if (typeof name !== "string" || !ANCHOR_NAME.test(name)) {
      throw new Error(
        `anchor's name is a word of letters, digits, - and _, starting with a letter: board.anchor("usb", face) declares one, board.anchor("usb") reads it. Got ${call}.`,
      );
    }
    if (rest.length > 0) {
      throw new Error(`anchor takes a name and, to declare it, one frame: board.anchor("usb", usb.face("-y")). Got ${call}.`);
    }
    if (frame === undefined) return readAnchor(self, name);
    if (!(frame instanceof Frame)) {
      const given: unknown = frame;
      const why = isLocalFrame(given)
        ? `this is one frame read in another's coordinates, what toLocal returns; make it a frame again with deck.toWorld(local)`
        : given instanceof Shape
          ? `a shape's own frame is shape.frame(), a face's shape.face("+z")`
          : isPoint(given)
            ? `a point becomes a frame with frame(x, y, z), or face.at(x, y) on a face`
            : `frames come from face(), frame() and frame(x, y, z)`;
      throw new Error(`anchor declares a name for a frame in world mm: board.anchor("usb", usb.face("-y")); ${why}. Got ${call}.`);
    }
    if (self.__s.declared.has(name)) {
      throw new Error(`this shape already declares "${name}"; a name is declared once on a shape. Give the second its own name, "${name}2". Got ${call}.`);
    }
    self.__s.declared.add(name);
    if (symbolicRefOf(frame) || self.__s.symbolicFrame) {
      return declareKernelAnchor(self, name, frame);
    }
    const back = inverse3(self.__s.site.m);
    const own = (v: V3) => mulMV(back, v);
    const declared: LocalAnchor = { origin: own(sub3(frame.origin, self.__s.site.t)), x: own(frame.x), y: own(frame.y), z: own(frame.z) };
    self.__s.site = { ...self.__s.site, anchors: { ...self.__s.site.anchors, [name]: [declared] } };
    return self;
  }

function shape_anchors(self: Shape): Record<string, Frame> {
    const all: Record<string, Frame> = {};
    for (const name of Shape.anchorNamesOf(self)) {
      try {
        all[name] = readAnchor(self, name);
      } catch (e) {
        Object.defineProperty(all, name, { enumerable: true, get: () => { throw e; } });
      }
    }
    return all;
  }

/** The anchor `name` of `shape` where it stands now, or the refusal naming why it cannot be read. */
function readAnchor(shape: Shape, name: string): Frame {
    if (Object.prototype.hasOwnProperty.call(shape.__s.kernelAnchors, name)) {
      return readKernelAnchor(shape, name, shape.__s.kernelAnchors[name]);
    }
    const { m, t, anchors } = shape.__s.site;
    const copies = anchors && Object.prototype.hasOwnProperty.call(anchors, name) ? anchors[name] : undefined;
    if (!copies) throw new Error(noAnchor(shape, name));
    const shown = (v: V3) => `[${v.map((k) => Number(k.toFixed(3)) + 0).join(", ")}]`;
    if (copies.length > 1) {
      throw new Error(
        `"${name}" is an anchor of ${copies.length} of the shapes this one is made of, at ${copies.map((c) => shown(add3(mulMV(m, c.origin), t))).join(", ")}, ` +
          `so which one is meant is not known. Read it from one of them before they are joined (post.anchor("${name}")), or declare it on each copy under a name of its own.`,
      );
    }
    const [a] = copies;
    const [x, y, z] = [a.x, a.y, a.z].map((v) => unit3(mulMV(m, v)));
    if (Math.abs(dot3(x, y)) > 1e-6 || Math.abs(dot3(y, z)) > 1e-6 || Math.abs(dot3(z, x)) > 1e-6) {
      throw new Error(
        `anchor "${name}" was stretched by a scale with unequal factors, and its axes are no longer square to each other. ` +
          `Read it before the scale, or scale by one factor: .scale(2).`,
      );
    }
    return new Frame(add3(mulMV(m, a.origin), t), x, cross3(z, x), z);
  }

/** Why `shape` has no anchor `name`: the op that let it go, or the names it has, nearest first. */
function noAnchor(shape: Shape, name: string): string {
    const lost = droppedAnchor(shape, name);
    if (lost) return lost;
    const names = Shape.anchorNamesOf(shape);
    if (!names.length) {
      return `this shape has no anchors, so none is called "${name}". Declare one where the shape is made, board.anchor("${name}", usb.face("-y")), then read it.`;
    }
    return `this shape has no anchor "${name}"; its anchors are ${list(byNearness(name, names).map((n) => `"${n}"`))}.`;
  }

/** The refusal for an anchor declared on a shape below `shape` that an op on the way did not carry, or undefined. */
function droppedAnchor(shape: Shape, name: string): string | undefined {
    const holds = (s: Shape) =>
      (!!s.__s.site.anchors && Object.prototype.hasOwnProperty.call(s.__s.site.anchors, name)) ||
      Object.prototype.hasOwnProperty.call(s.__s.kernelAnchors, name);
    const seen = new Set<Shape>();
    // Depth first, through shapes that lack it: the first one with a child that holds it let it go.
    const find = (s: Shape): { at: Shape; kid: number } | undefined => {
      for (const [kid, child] of s.__s.kids.entries()) {
        if (seen.has(child)) continue;
        seen.add(child);
        if (holds(child)) return { at: s, kid };
        const deeper = find(child);
        if (deeper) return deeper;
      }
      return undefined;
    };
    const found = find(shape);
    if (!found) return undefined;
    if (found.kid >= found.at.__s.firstCutter) {
      return `"${name}" is an anchor of a shape this one cuts away, and a cut keeps its base's anchors, never a cutter's. Read it from that shape: cutter.anchor("${name}").`;
    }
    let op = "shape";
    try {
      op = String((found.at.__s.emit(found.at.__s.kids.map((_, i) => i), () => 0) as { op?: unknown }).op ?? op);
    } catch {
      // A node that cannot be emitted outside a build is still a shape.
    }
    // An op that carries anchors lost none: the name was renamed there, as repeat numbers its copies'.
    if (CARRYING_OPS.includes(op)) return undefined;
    const method = DROPPING_OPS[op] ?? op;
    const why = MOVES_SURFACES[op] ?? "what it makes is a new shape, and where the anchor should be on it is not known";
    return (
      `"${name}" is an anchor of a shape that ${method} made this one from, and ${method} carries no anchors: ${why}. ` +
      `Read it before the ${method}, or declare it again on what ${method} returns.`
    );
  }

function shape_mate(self: Shape, mine: Frame | Shape | Group | ImportedPart, target: Frame | string, options: MateOptions | undefined, __args: unknown[]): Shape {
    const given = __args;
    const readsAnchors = (part: unknown): part is { anchor(name: string): Frame } =>
      part instanceof Shape || (isObject(part) && typeof (part as { anchor?: unknown }).anchor === "function");
    if ((given.length === 2 || given.length === 3) && typeof target === "string" && readsAnchors(mine)) {
      return self.mate(self.anchor(target), mine.anchor(target), options);
    }
    const pair = [mine, target];
    const wrong = pair.find((f) => !(f instanceof Frame));
    if ((given.length !== 2 && given.length !== 3) || wrong !== undefined || !(mine instanceof Frame) || !(target instanceof Frame)) {
      const why =
        given.length !== 2 && given.length !== 3
          ? `mate takes two frames (plus optional { gap, turn, flush }), or another shape and the anchor name the two share`
          : typeof wrong === "string"
            ? `"${wrong}" is a name: mate(board, ${JSON.stringify(wrong)}) mates the anchors both shapes name that, and two frames go this shape's first, plug.anchor(${JSON.stringify(wrong)})`
            : isLocalFrame(wrong)
              ? `one is a frame read in another's coordinates, what toLocal returns; make it a frame again with deck.toWorld(local)`
              : `frames come from anchor(name), face() and frame()`;
      const call = `.mate(${given.map((v) => (v instanceof Frame ? "a frame" : describeArgument(v))).join(", ")})`;
      throw new Error(`${why}: plug.mate(board, "usb"), plug.mate(plug.anchor("tip"), board.anchor("usb"), { gap: 0.2 }) or lid.mate(lid.face("-z"), base.face("+z")). Got ${call}.`);
    }
    const opts = parseMateOptions(options, "mate");
    if (symbolicRefOf(mine) || symbolicRefOf(target)) return mateShapeSymbolic(self, mine, target, opts);
    return mateFrameEager(self, mine, target, opts);
  }

/** The point of a shape's bounding box an anchor names, where the shape now stands. */
function anchorPoint(shape: Shape, anchor: unknown): V3 {
    const sides = anchorSides(anchor);
    if (typeof sides === "string") throw new Error(`in's anchor: ${sides}. Got .in(frame, ${describeArgument(anchor)}).`);
    const { m, t, hull } = shape.__s.site;
    const placed = hull!.map((piece) => moveHull(piece, m, t));
    const reach = (d: V3) => Math.max(...placed.map((piece) => hullReach(piece, d)));
    return [0, 1, 2].map((i) => {
      const axis: V3 = [0, 0, 0];
      axis[i] = 1;
      const hi = reach(axis);
      const lo = -reach(times3(axis, -1));
      return sides[i] > 0 ? hi : sides[i] < 0 ? lo : Number.isNaN(sides[i]) ? (hi + lo) / 2 : 0;
    }) as V3;
  }

function shape_shell(self: Shape, thickness: number, options: ShellOptions = {}): Shape {
    if (!isObject(options)) {
      throw new Error(`shell options are an object { open?, corners? }, got ${describeArgument(options)}`);
    }
    const extra = Object.keys(options).filter((k) => k !== "corners" && k !== "open");
    if (extra.length > 0) {
      throw new Error(`shell options have no key ${extra.map((k) => JSON.stringify(k)).join(", ")}; they are open and corners`);
    }
    const corners = options.corners ?? "round";
    if (corners !== "round" && corners !== "sharp") {
      throw new Error(`shell's corners is "round" or "sharp", got ${JSON.stringify(options.corners)}`);
    }
    requireSizes(".shell", "shell takes the wall thickness in mm, above zero: .shell(1.2)", [thickness], "above zero");
    let open: { selector: unknown; expect?: EdgeExpectation } | undefined;
    if (options.open !== undefined) {
      if (options.open instanceof FaceSelection) {
        const data = faceSelectionData(options.open);
        if (data.owner !== self) {
          throw new Error("shell's open face selection must come from the shape being shelled (shape.faces(...)), not another shape");
        }
        open = { selector: data.selector, ...(data.expectation ? { expect: data.expectation } : {}) };
      } else {
        open = { selector: normalizeFaceSelector(options.open as never, "shell({ open })") };
      }
    }
    return Shape.keepingAnchors(
      new Shape(
        ([child], visit) => ({
          op: "shell",
          child,
          thickness,
          ...(corners !== "round" ? { corners } : {}),
          ...(open ? { open: { ...open, selector: serializeSelectorValue(open.selector, visit) } } : {}),
        }),
        [self],
      ),
      self,
    );
  }

function shape_bridgeHoles(self: Shape, options: { on?: string | string[]; layer?: number; up?: PrintAxis | [number, number, number] } = {}): Shape {
    const on = printTrickTags("bridgeHoles", options, ["on", "layer", "up"], "step");
    const layer = options.layer ?? 0.2;
    requireSizes(".bridgeHoles", "bridgeHoles takes the printer's layer height in mm, above zero: .bridgeHoles({ layer: 0.2 })", [layer], "above zero");
    const named = options.up === undefined ? undefined : upOnThePrinter("bridgeHoles's up", options.up);
    const stepped: Shape = new Shape(
      ([child]) => {
        const up = named ?? stepped.__s.printUp;
        const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
        return {
          op: "bridge_holes",
          child,
          layer,
          ...(!asDrawn && { up: { x: up[0], y: up[1], z: up[2] } }),
          ...(on && { on }),
        };
      },
      [self],
    );
    stepped.__s.printUp = self.__s.printUp;
    stepped.__s.steppedUp = named ?? self.__s.steppedUp;
    stepped.__s.steppedBy = named ? "bridgeHoles" : self.__s.steppedBy;
    return Shape.keepingAnchors(stepped, self);
  }

function shape_teardropHoles(self: Shape, options: { on?: string | string[]; flat?: boolean; up?: PrintAxis | [number, number, number] } = {}): Shape {
    const on = printTrickTags("teardropHoles", options, ["on", "flat", "up"], "point");
    const flat = options.flat ?? false;
    if (typeof flat !== "boolean") {
      throw new Error(`teardropHoles's flat is true or false: .teardropHoles({ flat: true }); got ${describeArgument(flat)}`);
    }
    const named = options.up === undefined ? undefined : upOnThePrinter("teardropHoles's up", options.up);
    const pointed: Shape = new Shape(
      ([child]) => {
        const up = named ?? pointed.__s.printUp;
        const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
        return {
          op: "teardrop_holes",
          child,
          ...(flat && { flat }),
          ...(!asDrawn && { up: { x: up[0], y: up[1], z: up[2] } }),
          ...(on && { on }),
        };
      },
      [self],
    );
    pointed.__s.printUp = self.__s.printUp;
    pointed.__s.steppedUp = named ?? self.__s.steppedUp;
    pointed.__s.steppedBy = named ? "teardropHoles" : self.__s.steppedBy;
    return Shape.keepingAnchors(pointed, self);
  }

function shape_splitAt(self: Shape, height: number, options: SplitOptions = {}): [Shape, Shape, ...Shape[]] {
    requireSizes(".splitAt", "splitAt takes the height of the plane in mm: .splitAt(3)", [height], "any");
    const seam = seamOf(self.__s.printUp, options);
    const up = options.up === undefined ? self.__s.printUp : upOnThePrinter("splitAt's up", options.up);
    const asDrawn = up === undefined || (up[0] === 0 && up[1] === 0 && up[2] === 1);
    const pins = pinsOf(up ?? [0, 0, 1], options);
    const mark = markOf(options);
    const cut = { level: height, ...(!asDrawn && { up: vector(up) }) };
    const side = (over: boolean): Shape => {
      const kept = new Shape(
        ([child]) => ({ op: "split_at", child, ...cut, ...(over && { over }), ...(seam && { seam: seam() }), ...(pins && { pins: pins.fields() }) }),
        [self],
      );
      const marked = mark === undefined ? kept : markedOnTheCut(kept, mark, up ?? [0, 0, 1], over, seam && (self.__s.printUp ?? [0, 0, 1]));
      marked.__s.printUp = self.__s.printUp;
      marked.__s.steppedUp = self.__s.steppedUp;
      marked.__s.steppedBy = self.__s.steppedBy;
      return marked;
    };
    return [side(false), side(true), ...loosePins(self, cut, pins)];
  }

function shape_pieces(self: Shape, count: number): Shape[] {
    if (!Number.isInteger(count) || count < 2) {
      throw new Error(`pieces takes how many pieces the shape is in, 2 or more: .pieces(2); got ${describeArgument(count)}`);
    }
    return Array.from({ length: count }, (_, index) => {
      const piece = new Shape(([child]) => ({ op: "piece", child, index, of: count }), [self]);
      piece.__s.printUp = self.__s.printUp;
      piece.__s.steppedUp = self.__s.steppedUp;
      piece.__s.steppedBy = self.__s.steppedBy;
      return piece;
    });
  }

function shape_thicken(self: Shape, thickness: number, options: { side?: "both" | "out" | "in" } = {}): Shape {
    if (!(typeof thickness === "number" && Number.isFinite(thickness) && thickness > 0)) {
      throw new Error(`thicken takes a positive thickness in mm; got ${JSON.stringify(thickness)}`);
    }
    const side = options.side ?? "both";
    if (!["both", "out", "in"].includes(side)) {
      throw new Error(`thicken's side is "both", "out" or "in"; got ${JSON.stringify(side)}`);
    }
    return new Shape(([child]) => ({ op: "thicken", child, thickness, ...(side !== "both" ? { side } : {}) }), [self]);
  }

function shape_trim(self: Shape, tool: Shape | { plane: { point: PathPoint; normal: PathPoint } }, options: { keep: TrimKeep }): Shape {
    const keep = options?.keep;
    if (!["inside", "outside", "above", "below", "front", "back"].includes(keep)) {
      throw new Error(
        `trim needs { keep }: "inside" or "outside" a solid tool, "front" or "back" of a surface tool, "above" or "below" a plane; got ${JSON.stringify(keep)}. To cut without removing anything, use .split(tool)`,
      );
    }
    return cutting(trimBy(self, tool, keep));
  }

function shape_fillet(self: Shape, first: number | EdgeSelector, second: EdgeSelector | number, expectation?: EdgeExpectation, options?: FilletOptions, source = treatmentSource("fillet")): Shape {
    const [radius, raw] = sizeFirst(first, second);
    const selector = assertTreatmentSelector(raw, "fillet", radius);
    if (expectation) assertEdgeExpectation(expectation);
    assertFilletOptions(options);
    return new Shape(
      ([child], visit) => ({ op: "fillet", child, radius, selector: serializeSelectorValue(selector, visit), expect: expectation, recipe: options }),
      [self],
      undefined,
      { kind: "fillet", source },
      { expectation, rebuild: (e) => self.fillet(radius, selector, e, options, source) },
    );
  }

function shape_chamfer(self: Shape, first: number | EdgeSelector, second: EdgeSelector | number, third?: EdgeExpectation | ChamferOptions, fourth?: ChamferOptions, source = treatmentSource("chamfer")): Shape {
    const [distance, raw] = sizeFirst(first, second);
    const selector = assertTreatmentSelector(raw, "chamfer", distance);
    const [expectation, options] =
      fourth === undefined && isChamferOptions(third) ? [undefined, third] : [third as EdgeExpectation | undefined, fourth];
    if (expectation) assertEdgeExpectation(expectation);
    assertChamferOptions(options);
    return new Shape(
      ([child], visit) => ({ op: "chamfer", child, distance, selector: serializeSelectorValue(selector, visit), expect: expectation, ...chamferFields(options) }),
      [self],
      undefined,
      { kind: "chamfer", source },
      { expectation, rebuild: (e) => self.chamfer(distance, selector, e, options, source) },
    );
  }

function shape_filletVertices(self: Shape, radius: number, rawVertices: VertexSelector, expectation?: EdgeExpectation, options?: FilletOptions, source = treatmentSource("fillet")): Shape {
    const vertices = assertVertexSelector(rawVertices);
    if (expectation) assertEdgeExpectation(expectation);
    assertFilletOptions(options);
    return new Shape(
      ([child], visit) => ({ op: "fillet", child, radius, vertices: serializeSelectorValue(vertices, visit), expect: expectation, recipe: options }),
      [self],
      undefined,
      { kind: "fillet", source },
      { expectation, rebuild: (e) => self.filletVertices(radius, vertices, e, options, source) },
    );
  }

function shape_chamferVertices(self: Shape, distance: number, rawVertices: VertexSelector, expectation?: EdgeExpectation, options?: ChamferOptions, source = treatmentSource("chamfer")): Shape {
    const vertices = assertVertexSelector(rawVertices);
    if (expectation) assertEdgeExpectation(expectation);
    assertChamferOptions(options);
    return new Shape(
      ([child], visit) => ({ op: "chamfer", child, distance, vertices: serializeSelectorValue(vertices, visit), expect: expectation, ...chamferFields(options) }),
      [self],
      undefined,
      { kind: "chamfer", source },
      { expectation, rebuild: (e) => self.chamferVertices(distance, vertices, e, options, source) },
    );
  }

function shape_expect(self: Shape, expectation: EdgeExpectation): Shape {
    const asked = describeArgument(expectation);
    if (!self.__s.expectable) {
      throw new Error(
        `expect(${asked}) counts the edges of a fillet or chamfer, and this shape is neither. ` +
          `Write it on the selection, before the treatment: .edges(selector).expect(${asked}).fillet(radius) — ` +
          `or straight after the .fillet(...) or .chamfer(...) it checks.`,
      );
    }
    if (self.__s.expectable.expectation) {
      throw new Error(
        `this ${self.__s.treatment?.kind ?? "treatment"} already expects ${describeArgument(self.__s.expectable.expectation)}, ` +
          `written before it; keep one of the two expectations.`,
      );
    }
    assertEdgeExpectation(expectation);
    return carryMarks(self, self.__s.expectable.rebuild(expectation));
  }

function shape_cut(self: Shape, ...rest: (Shape | BoolOptions)[]): Shape {
    const { shapes, opts } = split(rest);
    const kids = [self, ...shapes];
    const cut = cutting(new Shape(
      ([base, ...tools]) => ({
        op: "difference",
        base,
        tools,
        blend: opts.blend ?? 0,
      }),
      kids,
    ));
    // A cut only takes material away: the base's faces keep their planes, though not its size.
    if (!opts.blend) {
      cut.__s.site = { ...self.__s.site, hull: undefined, made: self.__s.site.made };
      cut.__s.kernelAnchors = { ...self.__s.kernelAnchors };
      cut.__s.symbolicFrame = self.__s.symbolicFrame;
    } else Shape.keepingAnchors(cut, self);
    return cut;
  }

export { cutting, type ShapeState, upOnThePrinter, shape_material, shape_translate, shape_rotate, shape_mirror, shape_scale, shape_face, shape_frame, shape_in, shape_anchor, shape_anchors, shape_mate, shape_shell, shape_bridgeHoles, shape_teardropHoles, shape_splitAt, shape_pieces, shape_piece, shape_thicken, shape_trim, shape_fillet, shape_chamfer, shape_filletVertices, shape_chamferVertices, shape_expect, shape_cut };
