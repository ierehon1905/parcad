import { isObject } from "../selectors";
import { runState } from "./state";
import { type Process } from "./brief";
import { type GraphAnchor, type PrintAxis } from "./build";
import { mergeKernelAnchors, numberKernelAnchors } from "./frame-ref";
import { Frame, WORLD_SITE, anchorsInWorld, mergedAnchors, moveHull, type FaceDirection, type HullPart, type LocalFace } from "./frames";
import { type Group } from "./group";
import { type ImportedPart } from "./imports";
import { intersect, requireSizes, union } from "./primitives";
import { EdgeSelection, FaceSelection, VertexSelection, assertEdgeSelector, assertVertexSelector, describeArgument, normalizeFaceSelector, treatmentSource } from "./selections";
import { trimBy, type TrimKeep } from "./surfaces";
import { type PathPoint } from "./sweeps";
import { type V3, unit3 } from "./text-layout";
import { type BoolOptions, type ChamferOptions, type EdgeExpectation, type EdgeSelector, type Emit, type Expectable, type FaceSelector, type FilletOptions, type MateOptions, type Material, type PieceQuery, type ShellOptions, type SourceLocation, type SplitOptions, type TreatmentCall, type Vec3, type VertexSelector } from "./types";
import { cutting, type HoleCutter, type ShapeState, upOnThePrinter, shape_material, shape_translate, shape_rotate, shape_mirror, shape_scale, shape_face, shape_frame, shape_in, shape_anchor, shape_anchors, shape_mate, shape_shell, shape_bridgeHoles, shape_teardropHoles, shape_splitAt, shape_pieces, shape_piece, shape_thicken, shape_trim, shape_fillet, shape_chamfer, shape_filletVertices, shape_chamferVertices, shape_expect, shape_cut } from "./shape-ops";

/**
 * A solid, or a step on the way to one. Every method returns a new shape, so a
 * shape can be placed twice or kept as a tool, except `tag` and `material`,
 * which change this one.
 *
 * @remarks
 * A name belongs to the node: a named copy would be a second node built twice.
 */
export class Shape {
  /** @internal Where the script made this shape: the call stack, as the engine prints it. */
  readonly createdAt = runState.importCallStack ?? new Error().stack;

  /** @internal */
  readonly __s: ShapeState;

  /** @internal */
  constructor(
    emit: Emit,
    kids: Shape[],
    name?: string,
    treatment?: TreatmentCall,
    expectable?: Expectable,
  ) {
    const fromKid = treatment && kids[0] ? kids[0] : undefined;
    this.__s = {
      site: fromKid ? { ...fromKid.__s.site, hull: undefined } : WORLD_SITE,
      emit,
      kids,
      name,
      treatment,
      expectable,
      isReference: false,
      firstCutter: Number.POSITIVE_INFINITY,
      declared: new Set<string>(),
      definedKernelAnchors: [],
      kernelAnchors: fromKid ? { ...fromKid.__s.kernelAnchors } : {},
      symbolicFrame: fromKid ? fromKid.__s.symbolicFrame : false,
    };
  }

  /** @internal A primitive's flat faces and hull, in its own coordinates, for `face()` and `in()`'s anchor. */
  static withFaces(shape: Shape, made: string, faces: LocalFace[], hull?: HullPart[]): Shape {
    shape.__s.site = { ...WORLD_SITE, faces, hull, made };
    return shape;
  }

  /** @internal A union's hull: every part's, where they now stand; none if a part's is unknown. Its anchors are every part's. */
  static joined(shape: Shape, parts: Shape[]): Shape {
    const hulls = parts.map((part) => part.__s.site.hull && part.__s.site.hull.map((piece) => moveHull(piece, part.__s.site.m, part.__s.site.t)));
    shape.__s.site = { ...WORLD_SITE, hull: hulls.every((h) => h) ? hulls.flat() as HullPart[] : undefined, made: "union" };
    return Shape.mergingAnchors(shape, parts);
  }

  /** @internal Every anchor of `parts`, merged by name onto `shape`, whose own coordinates are the world's. */
  static mergingAnchors(shape: Shape, parts: Shape[]): Shape {
    const anchors = mergedAnchors(parts.map((part) => anchorsInWorld(part.__s.site)));
    if (anchors) shape.__s.site = { ...shape.__s.site, anchors };
    mergeKernelAnchors(shape, parts);
    return shape;
  }

  /** @internal `base`'s anchors carried onto `shape`, an op on it that leaves every position where it was. */
  static keepingAnchors(shape: Shape, base: Shape): Shape {
    shape.__s.symbolicFrame = base.__s.symbolicFrame;
    return Shape.mergingAnchors(shape, [base]);
  }

  /** @internal Source call that authored this selected-edge treatment. */
  get treatmentCall(): TreatmentCall | undefined {
    return this.__s.treatment;
  }

  /**
   * Name this shape's faces, for selectors (`on`, `between`) and for
   * `tag_extents` in the report. Changes this shape in place and returns it;
   * a second tag replaces the first everywhere the shape is used.
   *
   * @remarks
   * Tags are the only stable way to point at part of a model: they name the
   * step that made a surface, not its position in a list, so they survive any
   * change of dimensions or ordering.
   */
  tag(name: string): Shape {
    this.__s.name = name;
    return this;
  }

  /**
   * Mark this body as a reference: a real object the part is checked
   * against — a stack of coins, a tipped coin at a mouth — that is not the
   * part. Mark the shape the returned object names; it changes the shape in
   * place.
   *
   * - Built, drawn in blue, measured alone (`named_bodies`, `reference:
   *   true`) and against every body (`between_bodies`), so a `clear` or
   *   `interferes` check can name it.
   * - Never exported, probed, or counted: not in `bodies`, `volume_mm3`,
   *   `size` or `stands_on`.
   * - It may cut its own room in another body, `holder.cut(stack.offset(0.2))`;
   *   built into one any other way, it is refused.
   * - At least one body must not be a reference.
   *
   * @example
   *     const plate = box(60, 40, 3).at(0, 0, 1.5).tag("plate");
   *     const stack = cylinder(12, 20).at(0, 0, 13.5).reference();
   *     return { bodies: { plate, stack }, checks: [{ clear: ["plate", "stack"], atLeast: 0.2 }] };
   *
   * @remarks
   * A method on the shape rather than a `reference: [...]` list on the
   * returned object: the object then stays names-to-shapes with one data
   * key (`checks`); a name in a list can be misspelt and refer to nothing;
   * and the mark travels with the shape the way `.tag()` and `.material()`
   * do, read off the body the object names. Like a tag it changes the shape
   * in place, so every use of that shape carries it: a cut, which only takes
   * material away, may use it, and anything that would add its material to
   * the part is refused.
   */
  reference(): Shape {
    this.__s.isReference = true;
    return this;
  }

  /** @internal */
  get referenceBody(): boolean {
    return this.__s.isReference;
  }

  /**
   * Which way a body drawn in its assembled position prints: the axis that
   * points up on the printer. Mark the shape the returned object names.
   *
   * - `"+z"` is as drawn; `"-z"` prints it upside down; `"x"`,
   *   `"-x"`, `"y"`, `"-y"` stand it on a side; `[x, y, z]` is any direction.
   * - Never move a body to print it: the 3MF and the Print view turn each
   *   onto the bed. STL and STEP are as drawn.
   * - `print_check` measures overhang and bed fit this way up.
   * - Put the side people see on the bed: it prints smooth; supports mark the
   *   other.
   * - Bodies printed in place, such as a hinge, take none: draw them as they
   *   print, and let a `turns` or `slides` check move them ({@link TurnCheck}).
   *
   * @example
   *     // a pin drawn lying in its bracket, printed standing on its end
   *     const bracket = box(30, 12, 12).at(0, 0, 6).cut(cylinder(2.1, 14).rotate("y", 90).at(0, 0, 8));
   *     const pin = cylinder(2, 36).rotate("y", 90).at(0, 0, 8).printedUp("x");
   *     return { bracket, pin };
   *
   * @remarks
   * A body with none is stood as drawn. Where that is on an edge it is laid on
   * its largest flat side, and `print_check` asks for the call.
   */
  printedUp(up: PrintAxis | [number, number, number]): Shape {
    this.__s.printUp = upOnThePrinter("printedUp", up);
    return this;
  }

  /** @internal */
  get printedUpDirection(): [number, number, number] | undefined {
    return this.__s.printUp;
  }

  /**
   * Say this body is made another way than printing: cut from a
   * {@link sheet}. The print check then holds it to that process instead of
   * to a printer. Mark the shape the returned object names, like
   * `.reference()`; it changes the shape in place.
   *
   * - A body is one of: printed (the default), made, bought
   *   ({@link Shape.bought}), or a reference.
   * - A sheet body is one piece of the sheet; give each piece its own body.
   * - It may cut its own slot in another body, `frame.cut(shelf)`; built into
   *   one any other way, it is refused.
   *
   * @example
   *     const ply = sheet(18, { material: "birch plywood" });
   *     const shelf = box(600, 250, 18).at(0, 0, 9).made(ply);
   *     const bracket = box(40, 30, 4).at(0, -100, -2);
   *     return { shelf, bracket };
   */
  made(process: Process): Shape {
    if (!isObject(process) || process.kind !== "sheet") {
      throw new Error(`made() takes a process, which so far is a sheet: .made(sheet(18)); got ${describeArgument(process)}`);
    }
    this.__s.process = { ...process };
    return this;
  }

  /** @internal */
  get madeProcess(): Process | undefined {
    return this.__s.process;
  }

  /**
   * Say this body is bought, not made — a bearing, a magnet, an LED strip —
   * so its shape stands in for the real part and the print check leaves it
   * out. Mark the shape the returned object names; it changes the shape in
   * place.
   *
   * - `name` is what to buy, in your own words; the reply echoes it.
   * - It is measured and in `between_bodies` like any body, so a check can
   *   hold its fit: `{ clear: ["magnet", "holder"], atLeast: 0.1 }`.
   * - It may cut its own seat in another body, `holder.cut(magnet.offset(0.1))`;
   *   built into one any other way, it is refused.
   *
   * @example
   *     const holder = cylinder(8, 6).at(0, 0, 3).cut(cylinder(5.1, 3.2).at(0, 0, 4.5));
   *     const magnet = cylinder(5, 3).at(0, 0, 4.5).bought("10 x 3 mm neodymium magnet");
   *     return { holder, magnet };
   */
  bought(name: string): Shape {
    if (typeof name !== "string" || !name.trim()) {
      throw new Error(`bought() takes what is bought, in your own words: .bought("608 bearing"); got ${describeArgument(name)}`);
    }
    this.__s.purchase = name;
    return this;
  }

  /** @internal */
  get boughtName(): string | undefined {
    return this.__s.purchase;
  }

  /**
   * How this body looks in the window, and the colour a 3MF gives it for a
   * printer with several filaments. Nothing measured reads it, and an agent's
   * render shows it only with `materials: true`. Changes this shape in place
   * and returns it.
   *
   * - One material per solid: a body wears the outermost one in it, a union
   *   the first operand's, a cutter's never. Two colours are two bodies.
   *
   * @example return { base: box(40, 40, 10).material({ color: "#8a9099", metalness: 0.9 }), lid: box(40, 40, 2).at(0, 0, 7) }
   */
  material(material: Material): Shape {
    return shape_material(this, material);
  }

  /** @internal */
  get materialSpec(): Material | undefined {
    return this.__s.look;
  }

  /** @internal */
  get tagName(): string | undefined {
    return this.__s.name;
  }

  /** @internal Number a cylinder or cone; static, so a script never sees it on a shape. */
  static roundAs(shape: Shape, index: number): Shape {
    shape.__s.round = index;
    return shape;
  }

  /** @internal */
  get roundIndex(): number | undefined {
    return this.__s.round;
  }

  /** @internal Mark the cutter a hole helper drew; static, so a script never sees it on a shape. */
  static cutsHole(shape: Shape, cutter: HoleCutter): Shape {
    shape.__s.holeCutter = cutter;
    return shape;
  }

  /** @internal */
  get holeCutter(): HoleCutter | undefined {
    return this.__s.holeCutter;
  }

  /** @internal Shapes this one is built from. */
  get children(): readonly Shape[] {
    return this.__s.kids;
  }

  /** @internal The children whose material can end up in this shape: all but a cut's or a trim's tools. */
  get materialChildren(): readonly Shape[] {
    return this.__s.kids.slice(0, this.__s.firstCutter);
  }

  /** @internal Produce the JSON node, given ids already assigned to children. */
  toNode(childIds: number[], visit: (s: Shape) => number = () => 0): Record<string, unknown> {
    return this.__s.emit(childIds, visit);
  }

  /** Move by `x`, `y`, `z` millimetres from where the shape currently sits. */
  translate(x: number, y: number, z = 0): Shape {
    return shape_translate(this, x, y, z);
  }

  /**
   * Alias for {@link translate} that reads better when placing a feature.
   * On another shape's face, slanted or not, place it in that face's frame
   * instead of working out where it lands: `.in(slope.face("+z"), "bottom")`.
   * A world height on a tilted frame is `frame.reach`, a world point in it `frame.toLocal`.
   */
  at(x: number, y: number, z = 0): Shape {
    return this.translate(x, y, z);
  }

  /**
   * Rotate about an axis through the origin, in degrees. Positive turns
   * anticlockwise seen from the axis's + end: `.rotate("z", 90)` takes +X to
   * +Y, and `.rotate("x", 90)` takes +Z to -Y, so a Z cylinder lies along Y.
   * `{ at: [x, y, z] }` turns about the parallel axis through that point
   * instead: a lid about its hinge, `.rotate("x", 110, { at: [0, 30, 20] })`.
   * To lean a shape on another's face, tilt that face's frame and place it
   * in it, with no sin or cos: `.in(base.face("+z").tilt(25, "+y"), "bottom")`;
   * a world point in a tilted frame is `frame.toLocal([x, y, z])`, and where
   * it meets a world height `frame.reach("y", { z: 40 })`.
   */
  rotate(axis: Vec3 | "x" | "y" | "z" | [number, number, number], degrees: number, options?: { at?: [number, number, number] }): Shape {
    return shape_rotate(this, axis, degrees, options, Array.from(arguments as ArrayLike<unknown>));
  }

  /**
   * Reflect in the plane through the origin whose normal is `axis`:
   * `.mirror("x")` flips X, across the YZ plane.
   *
   * - A symmetric part is `union(half, half.mirror("x"))`.
   * - Mirror only a half. A body spanning the plane refills a hole cut on one
   *   side from its own uncut reflection; mirror the features, or cut after
   *   the union.
   *
   * @remarks
   * The refilled hole was measured: the part still builds and nothing warns.
   * A reflection is an isometry, so no surface changes type.
   */
  mirror(axis: Vec3 | "x" | "y" | "z"): Shape {
    return shape_mirror(this, axis, Array.from(arguments as ArrayLike<unknown>));
  }

  /**
   * Resize about the origin: one factor uniformly, three per axis.
   * `sphere(10).scale(2, 1, 0.5)` is an ellipsoid with semi-axes 20, 10, 5.
   *
   * - Factors must be positive; a reflection is `mirror`.
   * - Stretching turns circles into ellipses, which `curve: "circle"` no
   *   longer finds. Fillet after stretching.
   */
  scale(x: number, y = x, z = x): Shape {
    return shape_scale(this, x, y, z);
  }

  /**
   * A frame on one of this shape's flat faces, to place another shape on
   * with `in`.
   *
   * - `direction` is the way the face points now: `"+z"` or `"top"`, `"-y"`
   *   or `"front"`, `"+x"`, … or a vector; the nearest face is taken.
   * - Origin: the face's middle (an extrude's ends: its outline's 0, 0; its
   *   walls: that edge's middle, halfway up). z out, y up the face, x right
   *   seen from outside: a box's top has x +X y +Y, bottom x +X y -Y, back
   *   x -X, right x +Y, left x -Y, sides y +Z.
   * - Primitives resolve eagerly in JS; unions, blends, lofts, sweeps, shells,
   *   and placed shapes resolve in the kernel (or use `faces(...).frame()`).
   *
   * @example
   *     // a post 12 across and 15 tall, standing square on a 20° slope
   *     const wedge = extrude([[-30, 0], [30, 0], [30, 31.84], [-30, 10]], 50).in(frame().facing("+x"));
   *     const post = cylinder(6, 15).in(wedge.face("+z"), "bottom");
   *     return wedge.union(post);
   */
  face(direction: FaceDirection): Frame {
    return shape_face(this, direction);
  }

  /**
   * The frame this shape was made in, where its moves since have taken it:
   * its origin and its own X, Y and Z. A cylinder's axis is `frame().z`
   * through `frame().origin`; after a mirror, y is z × x.
   *
   * @example
   *     // a hole along a tilted rod's axis, through its whole length
   *     const rod = cylinder(4, 30).rotate("x", 30).at(0, 0, 20);
   *     return rod.cut(cylinder(1, 40).in(rod.frame()));
   */
  frame(): Frame {
    return shape_frame(this);
  }

  /**
   * This shape placed in a frame: its X, Y and Z run along the frame's x, y
   * and z, and its own origin, or the point `anchor` names, sits on the
   * frame's origin.
   *
   * - `anchor` names a point of the shape's bounding box by its sides, as
   *   the shape now stands: `"bottom"` stands it on the frame (a turned
   *   shape by its lowest point), `"bottom front"` puts its lower front edge
   *   there, `"top"` hangs it below. Unnamed axes keep the shape's own origin;
   *   `"center"` centres them on its box.
   * - Without one the shape is centred on the frame: a cutter cuts half its
   *   length deep, as a hole through a face wants.
   * - Frames come from `face`, `frame()`, `frame(x, y, z)` and `anchor(name)`.
   *
   * @example
   *     // a back leaning 25° from upright, its front on a line 20 in from the base's back edge
   *     const base = box(80, 70, 6).in(frame(), "bottom");
   *     const hinge = base.face("+z").edge("+y").at(0, -20).tilt(25, "+y");
   *     return base.union(box(80, 4, 100).in(hinge, "bottom front"));
   *
   * @remarks
   * For primitives and rigid unions of primitives, the anchor is resolved
   * eagerly in JS; after cuts, fillets, blends, lofts, sweeps, or shells, or
   * when placing in a kernel-resolved frame, `.in()` emits `place` so the
   * exact B-rep bounding box is measured in the kernel.
   */
  in(frame: Frame, anchor?: string): Shape {
    return shape_in(this, frame, anchor);
  }

  /**
   * Name a frame on this shape, so a part that imports it places against it
   * by name: `board.anchor("usb", face)` declares, `board.anchor("usb")` reads.
   *
   * - Declaring changes the shape in place and returns it; reading returns a
   *   `Frame` in world mm, moved by every `at`, `rotate`, `mirror`, `in` and
   *   `mate` since, and through `importPart`.
   * - z points out of the part, the way a neighbour comes from: out of a mouth.
   * - Kept by cut, fillet, shell and the like, never taken from a cutter; a
   *   union keeps every part's, and a name two parts share is refused on read.
   * - Place with `.in(board.anchor("usb"))`, or face it:
   *   `plug.mate(plug.anchor("tip"), board.anchor("usb"))`.
   *
   * @example
   *     // a board naming its USB mouth, and the wall in front of it with a port where the mouth is
   *     const pcb = box(21, 51, 1).in(frame(), "bottom");
   *     const usb = box(9, 7, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
   *     const board = union(pcb, usb).anchor("usb", usb.face("-y"));
   *     const wall = box(30, 12, 2).in(board.anchor("usb").at(0, 0, 1), "bottom");
   *     return { board, wall: wall.cut(box(11, 5, 8).in(board.anchor("usb"))) };
   *
   * @remarks
   * An anchor is the script's statement of a place, kept in the shape's own
   * coordinates, so it is exact through moves and through ops that leave
   * every position where it was; an op that makes a new shape from others
   * (`splitAt`, `pieces`, a patch) or moves its surfaces (`offset`,
   * `thicken`) carries none, and a read names it;
   * `repeat` numbers its copies' anchors. The reply measures each anchor on
   * the built part: `anchors` gives its origin, its z, `off_surface_mm`, 0 on
   * the surface, and there `z_points`, out of the body or into it. BOSL2,
   * build123d, Onshape and SolidWorks name frames on a part too; none
   * measures one.
   */
  anchor(name: string): Frame;

  anchor(name: string, frame: Frame): Shape;

  anchor(name: string, frame?: Frame, ...rest: unknown[]): Frame | Shape {
    return shape_anchor(this, name, frame, ...rest);
  }

  /**
   * Every anchor of this shape by name, each a `Frame` where the shape stands
   * now, as `anchor(name)` reads it.
   *
   * - A name two parts of a union share is refused when its value is read.
   *
   * @example
   *     // a plate drilled at every screw a motor's face names, wherever the motor stands
   *     const motor = box(42, 42, 4).in(frame(), "bottom");
   *     grid(2, 2, 31, 31).forEach(([x, y], i) => motor.anchor(`screw${i}`, motor.face("+z").at(x, y)));
   *     const holes = Object.values(motor.at(0, 0, 10).anchors()).map((f) => cylinder(1.7, 20).in(f));
   *     return box(60, 60, 5).at(0, 0, 16.5).cut(...holes);
   */
  anchors(): Record<string, Frame> {
    return shape_anchors(this);
  }

  /** @internal `copy`'s anchors renamed `name-index`, for the copies of a pattern: the dash keeps "a" and "a1" from numbering into one name. */
  static numberingAnchors(copy: Shape, index: number): Shape {
    const anchors = copy.__s.site.anchors;
    if (anchors) copy.__s.site = { ...copy.__s.site, anchors: Object.fromEntries(Object.entries(anchors).map(([name, copies]) => [`${name}-${index}`, copies])) };
    return numberKernelAnchors(copy, index);
  }

  /** @internal Every copy of every anchor of `shape`, where it stands, for the kernel to measure. */
  static graphAnchors(shape: Shape, body?: string): GraphAnchor[] {
    const vec = (v: V3): Vec3 => ({ x: v[0], y: v[1], z: v[2] });
    return Object.entries(anchorsInWorld(shape.__s.site) ?? {}).flatMap(([name, copies]) =>
      copies.map((a) => ({ name, ...(body !== undefined && { body }), origin: vec(a.origin), z: vec(unit3(a.z)) })),
    );
  }

  /** @internal The anchor names `shape` holds, for a refusal that lists them; static, so a script never sees it on a shape. */
  static anchorNamesOf(shape: Shape): string[] {
    return [...new Set([...Object.keys(shape.__s.site.anchors ?? {}), ...Object.keys(shape.__s.kernelAnchors)])];
  }

  /**
   * This shape moved so its frame `mine` lands on `target`, facing it by
   * default (origins meet, z axes oppose, x axes agree).
   *
   * - `plug.mate(board, "usb")` mates the anchors both name `"usb"`.
   * - Options `{ gap, turn, flush }`: `gap` separates along `target.z` (mm),
   *   `turn` twists around `target.z` (degrees), and `flush: true` aligns
   *   coplanar (`mine.z -> +target.z`, e.g. button top flush with panel top).
   *
   * @example
   *     // a lid seated 0.5 mm above a box, and a button flush with the lid top
   *     const base = box(40, 30, 20).in(frame(), "bottom");
   *     const lid0 = box(40, 30, 3).at(100, 0, 0);
   *     const lid = lid0.mate(lid0.face("-z"), base.face("+z"), { gap: 0.5 });
   *     const btn0 = cylinder(4, 5);
   *     return { base, lid, btn: btn0.mate(btn0.face("+z"), lid.face("+z"), { flush: true }) };
   *
   * @remarks
   * BOSL2's attach turns the child's anchor to point at the parent's the
   * same way, and CadQuery's Axis constraint defaults to anti-parallel;
   * build123d and Assembly4 make the two frames coincide and leave the flip
   * to whoever wrote one of them. Opposing is what lets both sides keep z
   * out of the part. The named form is SolidWorks' mate references, which
   * pair by name. The moved shape keeps its anchors.
   */
  mate(mine: Frame, target: Frame, options?: MateOptions): Shape;

  mate(target: Shape | Group | ImportedPart, name: string, options?: MateOptions): Shape;

  mate(mine: Frame | Shape | Group | ImportedPart, target: Frame | string, options?: MateOptions): Shape {
    return shape_mate(this, mine, target, options, Array.from(arguments as ArrayLike<unknown>));
  }

  /**
   * Move the surface outward by `distance` (or inward, if negative).
   *
   * Growing also rounds every convex edge by `distance`, which is the cheapest
   * way to break sharp corners on a printed part.
   */
  offset(distance: number): Shape {
    requireSizes(".offset", "offset takes one distance in mm, positive to grow and negative to shrink: .offset(0.5)", [distance], "any");
    return new Shape(([child]) => ({ op: "offset", child, distance }), [this]);
  }

  /**
   * Hollow this out, leaving a wall of `thickness` inside the current surface.
   *
   * - `open`: face(s) to remove for an open enclosure or tube — pass
   *   `shape.faces(...)` (with `.expect(...)`), or a `FaceQuery`. Omit `open`
   *   for a closed internal cavity.
   * - `corners`: `"round"` (default, constant wall thickness everywhere) or
   *   `"sharp"` (extends inner walls to meet, as Fusion's Shell does).
   * - Outer faces keep their tags through the shell; inner cavity and rim
   *   faces carry the shell's own tag.
   *
   * @example
   *     const block = box(40, 30, 20);
   *     return block.shell(2, { open: block.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }) });
   *
   * @remarks
   * Closed shells subtract the inward offset; open shells call OpenCASCADE's
   * `BRepOffsetAPI_MakeThickSolid` and measure every inner wall face against
   * the kept outer faces, refusing any wall thinner than `thickness` or
   * self-crossing. A turned part also hollows with `revolve`'s `wall`, and a
   * lofted one with `loft`'s.
   */
  shell(thickness: number, options: ShellOptions = {}): Shape {
    return shape_shell(this, thickness, options);
  }

  /**
   * Step the roof over every hole that opens up out of a flat ceiling, so it
   * prints without support: counterbore bridging, for a bolt hole in a pocket
   * printed open side down.
   *
   * - Call it last, on the body as it prints: it follows `.printedUp()`.
   *   `up` names that axis where more operations follow.
   * - `layer` is the layer height in mm, 0.2 by default.
   * - `on` names tags: only holes whose cutter or pocket carries one are
   *   stepped.
   * - Steps only a hole inside a flat ceiling, open straight up for two
   *   layers. A slot out through its edge, or a missing wall, still hangs;
   *   `print_check` says so.
   * - Refused when there is no such hole, or one `on` names cannot be stepped.
   *
   * @example
   *     // an M3 cap screw from below: the Ø6.5 head pocket's roof has the Ø3.4 hole in it
   *     const plate = box(20, 20, 8).at(0, 0, 4);
   *     return plate.cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4)).bridgeHoles();
   *
   * @remarks
   * Also called hanging holes. A slot from wall to wall one layer up, a
   * square the next, then the hole as drawn. The steps are found on the
   * built solid: each
   * ceiling's strands are laid the way that leaves least of it hanging with
   * its holes filled in, along one of its own straight edges, the shorter
   * bridge winning a tie, and holes side by side along that way share a slot.
   * A roof under two layers thick has no room for the steps and its hole is
   * left as drawn. A slicer's counterbore bridging (OrcaSlicer, Bambu Studio)
   * bridges part of one layer or closes the hole with a skin to drill out;
   * this is the geometry, and prints the same in any slicer.
   *
   * `on` is read on the solid, like `teardropHoles`'s: a hole is named when
   * its wall or the ceiling round it carries the tag. A named hole that
   * shares a slot with one `on` does not name is refused, since the slot
   * runs through both. Under `on` the steps carry the hole's tags. An older
   * host refuses `on` by name rather than stepping every hole.
   */
  bridgeHoles(options: { on?: string | string[]; layer?: number; up?: PrintAxis | [number, number, number] } = {}): Shape {
    return shape_bridgeHoles(this, options);
  }

  /**
   * Point the roof of every round hole lying on its side, so it prints
   * without support: the teardrop, two sides at 45° tangent to the circle
   * meeting over it.
   *
   * - Call it last, on the body as it prints: the point is up `.printedUp()`,
   *   +z as drawn. `up` names that axis where more operations follow.
   * - Cut the holes first, with `holeFor()`: the circle keeps its size.
   * - `on` names tags: only holes whose cutters carry one are pointed; the
   *   rest stay round.
   * - `flat: true` ends the sides on a flat at the hole's top, where the
   *   point would not fit.
   * - Refused when no hole lies square to the way up or has room over it,
   *   and when a hole `on` names cannot be pointed.
   *
   * @example
   *     // a clevis printed as drawn: its M4 pin hole is pointed, the dowel hole under it stays round
   *     const block = box(20, 12, 16).at(0, 0, 8);
   *     const pin = holeFor("M4", 20, { through: true }).rotate("y", 90).at(10, 0, 11).tag("pin");
   *     const dowel = cylinder(1.5, 22).rotate("y", 90).at(0, 0, 4).tag("dowel");
   *     return block.cut(pin, dowel).teardropHoles({ on: "pin" });
   *
   * @remarks
   * The RepRap teardrop; `flat` is the truncated one (BOSL2 `teardrop2d`
   * with `cap_h = r`, NopSCADlib's `truncate`). The holes are found on the
   * built solid: a cylinder seen from inside, its axis square to `up`, with
   * air under its whole roof and material over it. A roof too thin for the
   * point, r·0.41 over the hole, is left as drawn, and `flat` fits under any
   * roof. The flat is 0.83 of the radius wide, a bridge the sides hold. The
   * sides are exact planes tangent to the exact circle, at 45° to the bed,
   * which `print_check` passes.
   *
   * `on` is read on the solid too: a hole is named when one of its faces
   * carries the tag, so it does not matter whether the other holes are cut
   * before the call or after it. A tag follows a face through booleans,
   * fillets and moves, not offset, shell or intersect. A tag on a whole body,
   * `.cut(bore).tag("keel")`, names every hole in it, and a hole merged from
   * two cutters on one axis is named by either one's tag. Under `on` the
   * pointed faces carry the hole's tags, so `print_check` and an edge
   * query's `on` still name the hole; a plain call tags nothing new. A named
   * hole on its side is never left as drawn: one too near the surface for
   * the point, or with no whole roof, is refused. An older host refuses `on`
   * by name rather than pointing every hole.
   */
  teardropHoles(options: { on?: string | string[]; flat?: boolean; up?: PrintAxis | [number, number, number] } = {}): Shape {
    return shape_teardropHoles(this, options);
  }

  /**
   * Split the shape in two to print it as separate bodies: what lies under a
   * plane, and over it. With `seam` the cut is a curve and the halves lock.
   *
   * - `height` is along +z or `up`: the one `print_check` gives.
   * - `seam` needs a sideways cut, `up: "x"` or `"y"`. `"puzzle"` and
   *   `"dovetail"` size themselves.
   * - Or draw it: an open line of `[out, across]`, `out` along `up`, `across`
   *   from the middle of the face. It locks when wider past its neck.
   * - `pins: 2` lines up a flat cut for glue: loose pins, returned last.
   * - `mark: true` numbers both sides where it is hidden.
   * - The reply's `joints` says if they hold. Plain: add screws or glue.
   * - Return every side and pin as a body.
   *
   * @example
   *     // a 300 mm rail for a 256 mm bed: two halves that lock
   *     const rail = box(300, 40, 6).at(0, 0, 3);
   *     const [left, right] = rail.splitAt(0, { up: "x", seam: "puzzle" });
   *     return { left, right };
   *
   * @example
   *     // a tower too tall to print: flat halves on two loose pins, numbered
   *     const tower = cylinder(30, 340).at(0, 0, 170);
   *     const [lower, upper, pinA, pinB] = tower.splitAt(170, { pins: 2, mark: true });
   *     return { lower, upper, pinA, pinB };
   *
   * @example
   *     // the user's own seam: one smooth wave with a round head
   *     const rail = box(300, 40, 6).at(0, 0, 3);
   *     const wave = [[2, -26], { spline: [[1, -20], [-1, -13], [0, -6], [6, -6], [12, -7], [15, 0], [12, 7], [6, 6], [0, 6], [-1, 13], [1, 20]] }, [2, 26]];
   *     const [left, right] = rail.splitAt(0, { up: "x", seam: wave });
   *     return { left, right };
   *
   * @remarks
   * Refused when the plane misses the shape. A side in several pieces is
   * `under.pieces(4)`. The kernel finds room for the pins and sizes them;
   * state `{ count, across, deep }` to choose.
   * Each side is the shape's intersection with a region the kernel sizes from
   * the built solid, so no box has to be drawn around the part. `up` is read
   * when `splitAt` is called: a `.printedUp()` given to a piece afterwards
   * turns that piece on the printer and leaves the cut where it was. A
   * seam's walls run along `.printedUp()` as given before the cut, +z
   * otherwise. Past its ends the line goes straight on across the part. A
   * face over about 80 mm gets several knobs, and each post of a frame its
   * own. How strong the neck is is not measured.
   */
  splitAt(height: number, options: SplitOptions = {}): [Shape, Shape, ...Shape[]] {
    return shape_splitAt(this, height, options);
  }

  /**
   * Select ONE solid from a multi-piece shape (such as one side of `.splitAt()`)
   * by geometric intent instead of raw index order.
   *
   * - `at`: piece furthest along a direction (`"+x"`, `"-z"`, `[x, y, z]`, or `{ frame, axis }`).
   * - `in`: coordinate `Frame` scoping cardinal `at` and `nearest` (for tilted splits).
   * - `size`: `"largest"` or `"smallest"` by exact volume.
   * - `nearest`: piece whose centroid is closest to `[x, y, z]`.
   * - Combine keys to break ties; refuses ambiguous ties or single-solid inputs.
   *
   * @example
   *     // two posts left when a bridge is taken off: pick each by direction
   *     const gate = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22));
   *     const [under, over] = gate.splitAt(20);
   *     return { lintel: over, left: under.piece({ at: "-x" }), right: under.piece({ at: "+x" }) };
   */
  piece(query: PieceQuery): Shape {
    return shape_piece(this, query);
  }

  /**
   * All separate pieces of a shape that is in several, ordered along x, then y,
   * then z. Prefer {@link Shape.piece} with `{ at }`, `{ size }`, or
   * `{ nearest }` to select by geometric intent instead of positional index.
   *
   * - `count` is how many pieces there are; `print_check` and the refusal say.
   * - Refused when the shape is in another number of pieces, naming it.
   *
   * @example
   *     // two posts left when a bridge is taken off its top
   *     const gate = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22));
   *     const [under, over] = gate.splitAt(20);
   *     const [left, right] = under.pieces(2);
   *     return { lintel: over, left, right };
   */
  pieces(count: number): Shape[] {
    return shape_pieces(this, count);
  }

  /** @internal */
  get steppedByName(): string | undefined {
    return this.__s.steppedBy;
  }

  /** @internal */
  get steppedUpDirection(): [number, number, number] | undefined {
    return this.__s.steppedUp;
  }

  /**
   * This surface made a solid `thickness` mm thick, measured square to the
   * surface: Fusion's Thicken. The way to print, fillet or cut a surface.
   *
   * - `side`: `"both"` (default) centres the wall on the surface, `"out"`
   *   grows it on the normal side, `"in"` on the other.
   * - The normal is to the right of the curve's direction of travel (seen
   *   from +Z for an extrude or a loft): outward for an anticlockwise curve.
   * - Reports the measured thickness as `thickened_mm: { min, max }`; more
   *   than 1 % off anywhere is refused.
   * - Refused where the surface bends tighter than `thickness` on the growing
   *   side (the radius is in the message), and at a crease between faces.
   *
   * @example
   *     // a radius-40 dome, 2 mm thick inward: 2/3 · π · (40³ − 38³) = 19,117 mm³
   *     return surfaceRevolve([[40, 0], { through: [40 * Math.SQRT1_2, 40 * Math.SQRT1_2] }, [0, 40]]).thicken(2, { side: "in" });
   *
   * @remarks
   * The kernel offsets the surface exactly; the solid is then measured along
   * the normal at a grid of points on every face. A crease has no single
   * offset, so it is refused rather than mitred.
   */
  thicken(thickness: number, options: { side?: "both" | "out" | "in" } = {}): Shape {
    return shape_thicken(this, thickness, options);
  }

  /**
   * This surface cut by a tool, keeping the pieces on one side: Fusion's
   * Trim. `keep` depends on the tool (see `TrimKeep`).
   *
   * - A solid tool: `keep: "inside"` or `"outside"`.
   * - A surface tool: `"front"` (its normal side) or `"back"`. It must reach
   *   right across this surface.
   * - A plane, `{ plane: { point: [x, y, z], normal: [x, y, z] } }`:
   *   `"above"` (where the normal points) or `"below"`.
   * - To trim by a curve, trim by `surfaceExtrude(curve, h)` or an extruded
   *   solid.
   * - A tool that misses, or keeps all or none of the surface, is refused.
   *   To keep every piece, use `.split(tool)`.
   *
   * @example
   *     // a 40 × 40 sheet on y = 0, less the strip a radius-10 rod passes: 800 mm²
   *     return surfaceExtrude([[-20, 0], [20, 0]], 40).trim(cylinder(10, 100), { keep: "outside" });
   * @example surfaceExtrude([[-20, 0], [20, 0]], 40).trim({ plane: { point: [0, 0, 10], normal: [0, 0, 1] } }, { keep: "above" })  // 40 × 10
   */
  trim(tool: Shape | { plane: { point: PathPoint; normal: PathPoint } }, options: { keep: TrimKeep }): Shape {
    return shape_trim(this, tool, options);
  }

  /**
   * This surface cut along a tool, keeping every piece: Fusion's Split Face.
   *
   * - The tool is a solid, a surface or a plane, as `trim` takes.
   * - The pieces stay joined along the cut, as separate faces that a
   *   selector or a later trim can tell apart.
   *
   * @example
   *     // one 40 × 40 sheet as two 800 mm² faces, split at x = 0
   *     return surfaceExtrude([[-20, 0], [20, 0]], 40).split({ plane: { point: [0, 0, 0], normal: [1, 0, 0] } });
   */
  split(tool: Shape | { plane: { point: PathPoint; normal: PathPoint } }): Shape {
    return cutting(trimBy(this, tool, "both"));
  }

  /**
   * A new surface `distance` mm from this one along its normal: Fusion's
   * Offset Surface.
   *
   * - Negative `distance` moves against the normal (see `thicken` for which
   *   way the normal points).
   * - Reports the measured distance as `offset_mm: { min, max }`.
   * - Refused where the surface bends tighter than `distance` on the side it
   *   moves toward.
   *
   * @example
   *     // a radius-40 dome moved 5 mm out: 2π · 45² = 12,723 mm²
   *     return surfaceRevolve([[40, 0], { through: [40 * Math.SQRT1_2, 40 * Math.SQRT1_2] }, [0, 40]]).offsetSurface(5);
   */
  offsetSurface(distance: number): Shape {
    if (!(typeof distance === "number" && Number.isFinite(distance) && distance !== 0)) {
      throw new Error(`offsetSurface takes a non-zero distance in mm; got ${JSON.stringify(distance)}`);
    }
    return new Shape(([child]) => ({ op: "offset_surface", child, distance }), [this]);
  }

  /**
   * The B-rep faces a `FaceQuery` matches, for resolving a placement frame
   * with `.frame()`, open-face `.shell(t, { open })`, or traversing to
   * bordering edges via `.edges(...)`.
   *
   * - Match exact surface kind (`"plane"`, `"cylinder"`, `"cone"`, `"sphere"`,
   *   `"torus"`, `"bspline"`), normal (`facing`), symmetry axis (`parallel`),
   *   feature tag (`on`), or frame-scoped reductions (`in`, `at`, `band`, `nearest`).
   * - Combine branches with `any: [...]` (OR) or subtract with `not: {...}`.
   * - `.expect({ count })` verifies the exact face count on every build.
   *
   * @example
   *     const b = box(40, 30, 10);
   *     return b.faces({ facing: "+z" }).expect({ count: 1 }).edges().expect({ count: 4 }).fillet(2);
   */
  faces(selector: FaceSelector): FaceSelection {
    return new FaceSelection(this, normalizeFaceSelector(selector, "faces()"));
  }

  /**
   * The edges a selector matches, for a fillet, chamfer, smooth, or patch.
   *
   * - The selector is required: `.edges()` alone is refused.
   * - Query by face normal (`facing: "+z"` or `deck.z`), direction (`parallel`),
   *   feature tag (`on`, `between`), angle (`dihedral`), curve kind, length,
   *   set algebra (`any`, `not`), and scoped reductions (`in`, `at`, `band`, `nearest`).
   * - `at`, `band`, and `nearest` always measure over the edges that survive
   *   filters, `any`, and `not`.
   * - `.expect({ count })` turns a topology change into a clear build error.
   *
   * @example
   *     // a 20 mm cube with all 12 edges rounded 2 mm: 16³ + 6·16²·2 + 3π·2²·16 + (4/3)π·2³ = 7,805 mm³
   *     return box(20, 20, 20).edges({ dihedral: "convex" }).expect({ count: 12 }).fillet(2);
   *
   * @remarks
   * Legacy v1 compact strings (`">Z and |X"`) and `adjacentTo: { faceNormal }`
   * remain supported for existing scripts; prefer `EdgeQuery` objects with
   * `facing`, `any`, and `in` in new parts.
   */
  edges(selector: EdgeSelector): EdgeSelection {
    const normalized = assertEdgeSelector(selector, "edges()", (s) => `.edges(${s})`);
    return new EdgeSelection(this, normalized);
  }

  /**
   * The corners a selector matches, for a treatment of every edge meeting
   * there.
   *
   * - The selector is required: `.vertices()` alone is refused, not read as
   *   every corner. To round every outside edge, use
   *   `.edges({ dihedral: "convex" })`.
   * - Match with `{ at: { x: "max", y: "max", z: "max" } }`, optionally scoped
   *   with `in: frame`, `band`, `nearest`, `any`, or `not`.
   *
   * @example
   *     // one corner of a 20 mm cube rounded 2 mm: 8000 − 3·18·(4 − π) − (8 − (4/3)π) = 7,950 mm³
   *     return box(20, 20, 20).vertices({ at: { x: "max", y: "max", z: "max" } }).fillet(2);
   *
   * @remarks
   * Compact vertex strings (`">X and >Y and >Z"`) remain supported. The exact
   * backend expands each selected vertex to its incident edge set.
   */
  vertices(selector: VertexSelector): VertexSelection {
    const normalized = assertVertexSelector(selector);
    return new VertexSelection(this, normalized);
  }

  /** Round the edges matched by an authored selector. Either order: `.fillet(">Z", 2)` is `.fillet(2, ">Z")`. */
  fillet(radius: number, selector: EdgeSelector, expectation?: EdgeExpectation, options?: FilletOptions, source?: SourceLocation): Shape;

  fillet(selector: EdgeSelector, radius: number, expectation?: EdgeExpectation, options?: FilletOptions, source?: SourceLocation): Shape;

  fillet(
    first: number | EdgeSelector,
    second: EdgeSelector | number,
    expectation?: EdgeExpectation,
    options?: FilletOptions,
    source = treatmentSource("fillet"),
  ): Shape {
    return shape_fillet(this, first, second, expectation, options, source);
  }

  /**
   * Bevel the edges matched by an authored selector. Either order: `.chamfer(">Z", 1)` is `.chamfer(1, ">Z")`.
   *
   * - Unequal legs go last: `.chamfer(1.2, "<Z", { face: "-z", other: 0.4 })`, as on `.edges(...).chamfer`.
   */
  chamfer(distance: number, selector: EdgeSelector, expectation?: EdgeExpectation | ChamferOptions, options?: ChamferOptions, source?: SourceLocation): Shape;

  chamfer(selector: EdgeSelector, distance: number, expectation?: EdgeExpectation | ChamferOptions, options?: ChamferOptions, source?: SourceLocation): Shape;

  chamfer(
    first: number | EdgeSelector,
    second: EdgeSelector | number,
    third?: EdgeExpectation | ChamferOptions,
    fourth?: ChamferOptions,
    source = treatmentSource("chamfer"),
  ): Shape {
    return shape_chamfer(this, first, second, third, fourth, source);
  }

  /** @internal Round the edge set incident to selected corner vertices. */
  filletVertices(
    radius: number,
    vertices: VertexSelector,
    expectation?: EdgeExpectation,
    options?: FilletOptions,
    source = treatmentSource("fillet"),
  ): Shape {
    return shape_filletVertices(this, radius, vertices, expectation, options, source);
  }

  /** @internal Bevel the edge set incident to selected corner vertices. */
  chamferVertices(
    distance: number,
    vertices: VertexSelector,
    expectation?: EdgeExpectation,
    options?: ChamferOptions,
    source = treatmentSource("chamfer"),
  ): Shape {
    return shape_chamferVertices(this, distance, vertices, expectation, options, source);
  }

  /**
   * Check the fillet or chamfer just applied, as `.edges(sel).expect({ count })`
   * before it would: a build where its selector matches a different number
   * of edges fails aloud.
   *
   * - Only straight after `.fillet`, `.chamfer` or `.smooth`;
   *   anywhere else it is refused.
   * - `count` is `edges` on that treatment in an evaluate_part reply.
   * - One expectation per treatment: not here and on `.edges(...)` too.
   *
   * @example
   *     // a 40 × 20 × 10 block with its 4 upright edges rounded 2 mm: 8000 − 4·10·(2² − π·2²/4) = 7,966 mm³
   *     return box(40, 20, 10).fillet(2, "|Z").expect({ count: 4 });
   */
  expect(expectation: EdgeExpectation): Shape {
    return shape_expect(this, expectation);
  }

  /** Fuse this shape with the others; `{ blend: r }` rounds where they meet. */
  union(...rest: (Shape | BoolOptions)[]): Shape {
    return union(this, ...rest);
  }

  /**
   * Subtract each of `tools` from this shape, as one cut: the order they are
   * listed in does not matter. A cutter must pass through, not end on, the
   * faces it opens: make it at least 0.5 mm longer at each open end, or the
   * part keeps a sliver or fails to close.
   */
  cut(...rest: (Shape | BoolOptions)[]): Shape {
    return shape_cut(this, ...rest);
  }

  /** Keep only what this shape and the others all occupy. */
  intersect(...rest: (Shape | BoolOptions)[]): Shape {
    return intersect(this, ...rest);
  }
}
