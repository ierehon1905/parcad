/**
 * The parcad modelling language.
 *
 * - Millimetres. Every primitive is centred on the origin; place it with
 *   `.at(x, y, z)`.
 * - Shapes are values: reusing one reuses the node.
 * - A script returns one shape, or named bodies, `return { base, lid }`,
 *   which are measured apart and against each other and never fused.
 *   Selectors, tags and treatments work inside one body.
 * - To say something of the whole part, name its bodies in `bodies`:
 *   `return { bodies: { base, lid }, brief, checks }`. `brief: {...}` is what
 *   it is for, and `checks: [...]` rules the build must hold, judged on every
 *   build and reported first; see `Brief` and `Check`.
 * - Pick edges with a string, `">Z"` the top ones, `"|Z"` the upright ones,
 *   its terms joined by `and` only. A query says the rest: `{ any: [...] }` is
 *   either, `{ not: {...} }` is all but; see `EdgeQuery`.
 * - A part too long for the bed is cut with `splitAt(at, { up: "x", seam:
 *   "puzzle" })`: two halves that print flat and lock with no glue, the seam
 *   any curve you draw. Draw no peg, tab or dovetail yourself.
 * - A shape may be a *surface*: faces with no inside and free edges where it
 *   ends. It reports area and free edges instead of a volume; booleans,
 *   fillets, wall thickness and STL refuse it until `.thicken(t)` makes it a
 *   solid. See `surfaceLoft`.
 * - A large part may keep shared code in files beside `part.js`: `export` it
 *   from `lib.js`, then `import { slab } from "./lib.js"` in part.js. A file
 *   imports only files below it, never one that imports it back.
 *
 * A whole part, a rest for three pens:
 *
 *     const bar = box(80, 30, 12).fillet(6, "|Z").chamfer(1, ">Z").chamfer(1, "<Z");
 *     const pen = cylinder(6, 40).rotate("x", 90); // a cylinder's axis is z; turned about x, it is y
 *     const rest = bar.cut(pen.at(-24, 0, 7), pen.at(0, 0, 7), pen.at(24, 0, 7));
 *
 *     return {
 *       bodies: { rest },
 *       brief: { envelope: [90, 40, 20] },
 *       checks: [{ size: { is: [80, 30, 12] } }, { wall: { min: 2 } }],
 *     };
 *
 * @remarks
 * A script builds a description of intent; no geometry is computed in
 * JavaScript. `build()` flattens it to the JSON graph the Rust core evaluates,
 * which is what lets a script outlive a change of kernel. The report measures
 * each body by name and every pair (`clear` by how much, `interfering` by how
 * many mm³); STEP writes one solid per body and STL all of them into one file.
 * Nothing joins one body to another: each sits where its script placed it.
 * Surfaces are Fusion's surface workspace: `surfaceLoft`, `surfaceExtrude`,
 * `surfaceRevolve` and `surfaceSweep` make one; `trim`, `split`,
 * `offsetSurface`, `patch` and `stitchSurfaces` edit and join them; STEP
 * carries one exactly, and named bodies may mix solids and surfaces.
 */

export {
  brief,
  sheet,
  type SheetOptions,
  type Process,
  type Brief,
  note,
  __parcadTakeNotes,
} from "./dsl/brief";
export {
  type Doc,
  type GraphAnchor,
  type Requirement,
  type PrintAxis,
  PrintedTogether,
  printedTogether,
  build,
} from "./dsl/build";
export { dropIn } from "./dsl/joints";
export {
  type Part,
  type Check,
  type TurnCheck,
  type SlideCheck,
  type Mechanism,
  type Movement,
  type Joint,
  type Law,
  type GraphMechanism,
  type GraphJoint,
} from "./dsl/checks";
export {
  Group,
  group,
} from "./dsl/group";
export {
  type FrameAxis,
  type FaceDirection,
  type FrameLine,
  type LocalFrame,
  Frame,
  frame,
} from "./dsl/frames";
export {
  spurGearOutline,
  spurGearPair,
} from "./dsl/gears";
export {
  scriptBudget,
  type ReactionDiffusionOptions,
  simulateReactionDiffusion,
  outlineCrossings,
  outlineGaps,
} from "./dsl/generative";
export {
  type Fit,
  METRIC_FASTENERS,
  type HoleFit,
  type HoleKind,
  type HoleFitEntry,
  __parcadRunPart,
  __parcadRunsAgain,
  __parcadTakeHoles,
  type SizedHole,
  holeDiameter,
  tapDrill,
  clearance,
  counterbore,
  type HoleOptions,
  holeFor,
} from "./dsl/holes";
export {
  type PartReader,
  __parcadReadPartsWith,
  type FontReader,
  type FontTable,
  __parcadReadFontsWith,
  type DeclaredVariants,
  __parcadTakeVariants,
  type ImportedPart,
  type PartParams,
  type VariantRules,
  partParams,
  importPart,
} from "./dsl/imports";
export {
  type FileHost,
  __parcadReadFilesWith,
  __parcadUsesModules,
  __parcadFileUrl,
  __parcadCompile,
  __parcadFileBody,
  type FileFrame,
  __parcadFrames,
  __parcadModuleExports,
  __parcadStarExports,
  __parcadImport,
  type Failure,
  __parcadFailure,
  __parcadPartBody,
  __parcadShadowedBuiltins,
  __parcadShadowedBuiltinMessage,
  type PartKeyLabel,
  __parcadLabelledPartKeys,
} from "./dsl/modules";
export {
  box,
  sphere,
  cylinder,
  torus,
  cone,
  countersink,
  type OutlinePoint,
  type ExtrudeRegion,
  extrude,
  ngon,
  union,
  intersect,
  repeat,
  grid,
  type PolarOptions,
  polar,
  around,
} from "./dsl/primitives";
export {
  Line2d,
  hull,
  inset,
  line2d,
  outset,
  vesaPattern,
} from "./dsl/geometry2d";
export {
  type CurveEntry,
  type SectionEntry,
  type SectionPoint,
  revolve,
} from "./dsl/section";
export {
  FaceSelection,
  EdgeSelection,
  VertexSelection,
} from "./dsl/selections";
export {
  Shape,
} from "./dsl/shape";
export {
  type TrimKeep,
  type CurveOptions,
  surfaceExtrude,
  surfaceRevolve,
  type LoftCurve,
  surfaceLoft,
  surfaceSweep,
  stitchSurfaces,
} from "./dsl/surfaces";
export {
  svgPath,
  svg,
  type SvgOptions,
} from "./dsl/svg";
export {
  type PathPoint,
  type HelixPath,
  type SplinePath,
  type SweepOptions,
  pipe,
  type LoftSection,
  loft,
  type WallSpec,
  sweep,
} from "./dsl/sweeps";
export {
  text,
  type TextOptions,
} from "./dsl/text";
export {
  type TextPlacement,
} from "./dsl/text-layout";
export {
  type HoleCouponOptions,
  holeCoupon,
  type ThreadSize,
  type ThreadOptions,
  threadedRod,
  threadedHole,
} from "./dsl/threads";
export {
  type Vec3,
  type BoolOptions,
  type AxisDirection,
  type DirectionRef,
  type AxisRef,
  type SurfaceKind,
  type AxisBands,
  type FaceQuery,
  type FaceSelector,
  type AimOptions,
  type MateOptions,
  type PieceQuery,
  type ShellOptions,
  type SplitOptions,
  type PinOptions,
  type EdgeQuery,
  type EdgeSelector,
  type VertexQuery,
  type VertexSelector,
  type EdgeExpectation,
  type Material,
  type FilletOptions,
  type FilletRecipe,
  type SmoothOptions,
  type ChamferOptions,
  type SourceLocation,
  type TreatmentSource,
  __parcadTreatmentSource,
} from "./dsl/types";
