# ParCAD Core v2: Selectors, Lineage, Frames & Modularity Plan

**Status:** Proposal / Engineering Plan (2026-12-20)  
**Scope:** `parcad-core`, `parcad-occt`, `vendor/opencascade`, `app/src/dsl.ts`, `tools/check.sh`  
**Constraint:** **User data is sacred.** Existing `.js` part scripts and saved `.json` intent graphs must continue to build without breakage, while freeing the kernel and future scripts from v0.0.x design scars.

---

## 1. Executive Summary: What Stays vs. What Moves

ParCAD's core thesis is right and should **not** be abandoned:
- **Kernel-agnostic JSON intent graph** (`Doc` / `Op`) with feature-gated `requires` ([envelope.rs](../crates/parcad-core/src/envelope.rs))
- **Exact B-rep kernel + closed-form / measured verification** ("refuse rather than approximate")
- **Descriptive, checked selectors** (`.expect({ count })`, smooth-edge exclusion, failure edge listings)
- **Provenance-based naming** (`on`, `between`, `generatedBy`) instead of transient topology indices

What **must** move to break through the current complexity ceiling:
1. **Monolith breakup + mechanical size guardrails** — `backend.rs` (~10,000 LOC) and `dsl.ts` (~10,500 LOC) must be split and protected by a line-count ratchet in `tools/check.sh`.
2. **Exact OCCT topology bindings + single lineage engine** — stop guessing curves from polylines and hashing micron-rounded `FaceKey`s; unify `EdgeLineage.faces_by_source` into `FaceMakers` using OCCT `IsSame` identity.
3. **Unified Selector AST with first-class Faces and Frame/Vector relativity** — one composable query algebra (filter -> combine -> reduce), first-class `faces(...)`, arbitrary vectors / local `Frame`s instead of world-only `±x/±y/±z`, and `any` (OR).
4. **Kernel-resolved `FrameRef` in the IR** — keep the eager numeric fast-path (`Site` / `LocalFace` / `HullPart`) for pure primitives while adding symbolic `FrameRef` + `Op::Place` / `Op::DefineAnchor` so `.face()`, `.in()`, `.anchor()`, and `.mate()` work after *any* boolean, fillet, loft, sweep, or shell.
5. **Orthogonal core `Op` set** — 2D profiles with holes, open-face `Op::Shell`, composable multi-body groups (lifting root-only `Op::Bodies`), and separating FDM process macros (`BridgeHoles`, `TeardropHoles`) from fundamental B-rep ops.

---

## 2. Backward Compatibility Without Becoming Captives

How we protect every existing user script and saved JSON graph **without** maintaining two parallel kernels:

```mermaid
flowchart LR
    subgraph Authoring["Authoring Surface"]
        V1JS["Existing v1 .js scripts<br/>(deprecated aliases still work)"]
        V2JS["New v2 .js scripts<br/>(what read_docs teaches)"]
    end

    subgraph Boundary["Single Normalization Boundary"]
        DSL["dsl/ (compiles both to v2 IR)"]
        Compat["parcad-core/src/compat.rs<br/>(upgrades v1 JSON -> v2 IR)"]
    end

    subgraph Kernel["Single Clean Kernel"]
        IR["Clean v2 Graph IR<br/>(SelectorExpr, FrameRef, FaceMakers)"]
        OCCT["parcad-occt (one evaluator)"]
    end

    V1JS --> DSL --> IR
    V2JS --> DSL --> IR
    V1JSON["Saved v1 .json graphs"] --> Compat --> IR
    IR --> OCCT
```

### Four concrete rules (Product-Owner Migration Policy)
We are early and already have real users. **Zero user parts may break**, yet we must not stay trapped by v0.0.x syntax:

1. **Normalize at the door, execute one IR in the kernel.**
   - Legacy JSON graphs (without `"selector-v2"` in `requires`) are parsed by an isolated `compat.rs` module and lowered into the single v2 `SelectorExpr` AST before `parcad-occt` ever sees them.
   - Example: legacy `EdgeSelector::Directional(">Z and |X")` lowers to:
     `And([Extrema(World, +Z, scope: Global), Parallel(World, X)])`.
   - Legacy `EdgeQuery` lowers to the exact AST matching its historical evaluation order (preserving global extrema when `on` was absent, and local extrema when `on` was present), so **zero existing graphs change behavior**.
2. **Additive DSL + hidden legacy aliases (`read_docs` hygiene).**
   - Every v1 JS call (`edges(">Z")`, `edges({ adjacentTo: { faceNormal: "+z" } })`, `shell(2)`, `bridgeHoles()`, `teardropHoles()`) remains callable in the sandbox and covered by a permanent `eval/compat/` test suite.
   - `read_docs` documents **only** the canonical v2 surface (with a brief compatibility note), so AI agents write clean v2 by default for new parts.
3. **Surgical edits stay surgical; non-trivial edits offer a verified upgrade.**
   - When an existing user script uses v1 patterns, `evaluate_part` still builds it with **zero errors and zero nagging** on a small tweak (e.g., changing a dimension).
   - Add a **deterministic, verified migration helper** (`parcad migrate part.js` CLI + `upgrade_script` MCP tool, or opt-in preview) that rewrites legacy selectors (`edges(">Z and |X")`, `adjacentTo: { faceNormal }`, manual cavity shells) into canonical v2 syntax **and proves geometric equivalence** (matching volume, bounds, face/edge counts, and checks against the original build before proposing the diff).
   - Server instructions guide AI agents: leave v1 syntax alone for quick parameter tweaks; when doing a substantial rework of an older part, run the migration helper (or rewrite to v2) so the part doesn't accumulate mixed v1/v2 debt.
4. **Feature-gated forward safety stays intact.**
   - New IR constructs stamp `GRAPH_FEATURES` / `envelope::FEATURES` ids (`selector-v2`, `face-selectors`, `frame-ref`, `shell-open-faces`, `profile-holes`, `body-groups`), so older hosts refuse newer graphs cleanly by name.

---

## 3. Mechanical Guardrails: Never Allow 10k-Line Files Again

Monoliths happen incrementally: every session adds "just 150 lines" to `backend.rs` or `dsl.ts` because it's already open. Code review alone doesn't stop it — **a mechanical gate in `tools/check.sh --fast` does.**

### Why `dsl.ts` became 10,583 lines (Root Cause)
Four places in the repo hardcoded `app/src/dsl.ts` as a single raw file (`include_str!` / `?raw`):
- `crates/parcad-host/src/docs.rs` (`include_str!("../../../app/src/dsl.ts")` for `read_docs` JSDoc extraction)
- `crates/parcad-host/src/editor_types.rs` (`include_str!("../../../app/src/dsl.ts")` for `.parcad/types/dsl.ts`)
- `app/src/intellisense/worker.ts` & `analyzer.test.ts` (`import dslSource from "../dsl.ts?raw"` for the in-browser TypeScript language service)
- `crates/parcad-host/build.rs` (hardcoded `["dsl.ts", "selectors.ts", "glyphs.ts", "svg-file.ts"]` rerun list)

Because every new API had to appear in `read_docs` and editor hover/autocomplete, everything was forced into one file. Fixing those four loaders in Phase 0 is what structurally eliminates the monolith pressure.

### Implemented Gate: `tools/check-file-sizes.sh` (runs in < 0.1 s in `--fast` and CI)
- **Hard ceiling for all source files (`.rs`, `.ts`, `.tsx`):** `650 code LOC` for production files and `900 code LOC` for dedicated test files (counting non-blank, non-comment code lines so JSDoc `@example`/`@remarks` and Rust design comments are never penalized).
- **Shrinking ratchet file (`tools/file-size-ratchet.txt`)** for existing oversized files during transition:
  - Any file listed in the ratchet may **never grow** above its recorded ceiling.
  - Whenever a refactor shrinks a ratcheted file, `tools/check-file-sizes.sh --update-ratchet` tightens the ceiling until the file drops below `650 code LOC` and leaves the ratchet permanently.
  - No new file may ever be added to the ratchet.
- **Module barrels:**
  - `app/src/dsl/` exports are re-exported through a thin `app/src/dsl.ts` barrel, while `parcad-host/build.rs`, `docs.rs`, `editor_types.rs`, and `app/src/intellisense/worker.ts` automatically load all files in `app/src/dsl/*.ts`.
  - `crates/parcad-occt/src/backend/` is a clean 21-file module tree with `mod.rs` at 86 code LOC.

---

## 4. Phased Technical Plan

### Phase 0: Guardrails & Mechanical Module Split (Zero Behavior Change) — **DONE (2026-12-20)**
**Goal:** Break the two 10k-line monoliths so every subsequent phase touches small, isolated modules and multiple sessions can run without colliding.

- Add `tools/check-file-sizes.sh` + `tools/file-size-ratchet.txt` into `tools/check.sh` (`--fast` and full lanes).
- Split `crates/parcad-occt/src/backend.rs` (~9,957 LOC) into:
  - `backend/mod.rs` — public entrypoints (`build`, `build_part`, `check_fit`, `inspect_edge_target`)
  - `backend/topology.rs` — edge/vertex/face inspection & logical edge grouping
  - `backend/lineage.rs` — `FaceMakers`, `EdgeLineage`, `NamedFaces`, `TreatmentFeatures`
  - `backend/selectors.rs` — selector resolution & expectations
  - `backend/cache.rs` — `BuildCache`, subtree keys, reuse
  - `backend/repair.rs` — `treat_before_cuts`, `probe_below`, seam diagnostics, validity/slip checks
  - `backend/ops/` — `primitives.rs`, `boolean.rs`, `sweep.rs`, `loft.rs`, `thread.rs`, `shell_offset.rs`, `treatment.rs`, `print_tricks.rs`
- **Unlock `dsl.ts` first** by updating its four single-file raw consumers (`parcad-host/build.rs`, `parcad-host/src/docs.rs`, `parcad-host/src/editor_types.rs`, and `app/src/intellisense/worker.ts` + `analyzer.test.ts`) to automatically load `app/src/dsl/*.ts` (directory walk in `build.rs` + `import.meta.glob` in Vite).
- Split `app/src/dsl.ts` (~10,583 LOC) into `app/src/dsl/`:
  - `index.ts` (barrel re-export), `shape.ts`, `frames.ts`, `anchors.ts`, `selectors.ts`, `section.ts`, `primitives.ts`, `surfaces.ts`, `checks.ts`, `brief.ts`, `variants.ts`, `modules.ts`, `fasteners.ts`, `gears.ts`, `holes.ts`, `errors.ts`
- **Acceptance gate:** `tools/check.sh` passes 100% unchanged; every file in `backend/` and `dsl/` is under 800 LOC; `read_docs` tests pass unchanged.

---

### Phase 1: Exact OCCT Inspection + Unified Lineage Engine — **DONE (2026-12-20)**
**Goal:** Replace heuristic polyline reverse-engineering and duplicate `FaceKey` geometric hashing with exact OCCT kernel queries and one lineage system.

#### 1A. Bind exact OCCT curve/surface/adjacency APIs in `vendor/opencascade`
Currently [backend.rs:1083-1280](file:///Users/leon/dev/parcad/crates/parcad-occt/src/backend.rs#L1083-L1280) samples edges into polylines, fits 3-point circles to guess `CurveKind`, computes `edge.centre` as unweighted sample mean, samples face normals only at `edge.start_point()`, and maps edge->face adjacency by hashing micron-rounded polylines (`Vec<[i64; 3]>`).

Add thin C++/Rust bindings in `vendor/opencascade`:
- `Edge::curve_info()` via `BRepAdaptor_Curve`: exact `GeomAbs_CurveType` (`Line`, `Circle`, `Ellipse`, `BSpline`, `Bezier`, `Other`), exact `gp_Circ` (center, axis, radius, closed), exact `gp_Lin` direction, exact arc length (`GCPnts_AbscissaPoint`), and exact midpoint at arc-length `0.5`.
- `Face::surface_info()` via `BRepAdaptor_Surface`: exact surface type (`Plane`, `Cylinder`, `Cone`, `Sphere`, `Torus`, `BSpline`, `Other`), axis/normal/radius.
- `Shape::edge_face_map()` via `TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, map)`: exact topological adjacency using OCCT `TShape` identity, sampling outward normals and edge tangents at the **arc-length midpoint** (with fallback if degenerate), not `start_point()`.

#### 1B. Collapse `EdgeLineage.faces_by_source` into `FaceMakers`
Today `backend.rs` maintains **two** parallel face-tracking structures:
- `FaceMakers`: `Rc<Vec<(Face, Vec<Chain>)>>` using exact `Face::identity()` (`IsSame`), O(faces).
- `EdgeLineage.faces_by_source`: `BTreeMap<String, Vec<Face>>`, separately propagated through every op and converted to `HashMap<FaceKey, Vec<String>>` via micron-rounded edge polylines!

```mermaid
flowchart TB
    subgraph Today["Today (Duplicated + Fragile)"]
        T1["FaceMakers<br/>Face::identity() -> NodeId chains"]
        T2["EdgeLineage.faces_by_source<br/>Tag -> Vec&lt;Face&gt; -> FaceKey micron hashes"]
        T3["Op::Shell preserves FaceMakers<br/>but wipes faces_by_source!"]
    end

    subgraph V2["Phase 1 Target (Unified)"]
        V1["TopologyLineage<br/>Face::identity() -> NodeId chains<br/>Edge::identity() -> NodeId chains (boolean seams & generated)"]
        V2D["Tag lookup = join(NodeId chains, Doc.nodes[id].tag)"]
        V3["Works uniformly through booleans, fillets, transforms, AND Shell outer faces"]
    end

    Today -.->|"unify"| V2
```

- Derive `tags_of(face)` directly from `FaceMakers` + `Doc` (respecting copy-tag semantics explicitly in one place).
- Track `generatedBy` edge provenance via `Edge::identity()` (`IsSame`) instead of `edge_key` polylines.
- Fix `Op::Shell` so outer faces automatically keep their tags (only newly created cavity faces get the shell node's tag).
- **Acceptance gate:** All `eval/cases/` pass with identical geometry; benchmark `fitted-ring` / complex assemblies for speedup; zero `FaceKey` polyline hashing left in lineage.

---

### Phase 2: Unified Selector Algebra + First-Class Faces + Relative Frames — **DONE (2026-12-20)**
**Goal:** Replace the flat 11-key edge bag + separate string parser with one composable, frame-aware query language over Faces, Edges, and Vertices.

#### 2A. Unified AST (`SelectorExpr`)
Instead of a flat struct where filter precedence is implicit and broken (`not` + `at` bug at [backend.rs:2992](file:///Users/leon/dev/parcad/crates/parcad-occt/src/backend.rs#L2992)), separate **Selection Pipeline Stages**:

```rust
pub enum EntityKind { Face, Edge, Vertex }

pub enum SelectorExpr {
    /// All entities of the target kind on the shape (default base set).
    All,
    /// Atomic predicate over an entity (never computes extrema).
    Where(Predicate),
    /// Set algebra — arbitrary nesting, including `Any` (OR) for joint fillets.
    And(Vec<SelectorExpr>),
    Any(Vec<SelectorExpr>),
    Not(Box<SelectorExpr>),
    /// Scoped reduction: ALWAYS computes min/max/nearest/sort over the
    /// surviving set from `input`, along an arbitrary axis or Frame!
    Reduce {
        input: Box<SelectorExpr>,
        op: ReduceOp, // At { axis_or_frame, extreme }, Nearest { point }, Band { axis, min, max }
    },
    /// Topology traversal (first-class faces <-> edges <-> vertices).
    Traverse {
        from: Box<SelectorExpr>,
        step: Traversal, // FaceEdges, EdgeFaces, FaceVertices, VertexEdges
    },
}
```

#### 2B. Relative directions & Frames (killing world-axis lock-in)
Replace `AxisDirection` (`+x`..`-z` only) with `DirectionRef`:
- Cardinal shorthand (`"+z"`, `"-y"`, `"top"`, `"front"`)
- Arbitrary unit vector (`[0, -0.208, 0.978]`)
- **Frame axis** (`deck.z`, `deck.x`, or `in: deck` scoping `at`, `facing`, and `parallel` into `deck`'s local coordinate system!)

Example on a 12° tilted deck — impossible cleanly today, trivial in v2:
```js
// First-class faces + frame-relative direction + traversal to edges:
const deckTop = body.faces({ on: "deck", facing: deck.z }).expect({ count: 1 });
const rims = deckTop.edges({ curve: "circle", role: "hole" }).expect({ count: 4 });
rims.chamfer(0.5);

// True open-face shelling:
const enclosure = outerBlock.shell(2, {
  open: outerBlock.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }),
});

// Joint fillet over two distinct edge groups in ONE rolling-ball pass:
body.edges({ any: [
  { between: ["arm", "hub"] },
  { on: "lip", dihedral: "convex", at: { z: "max" } },
]}).fillet(2);
```

#### 2C. Compatibility & Dual-Parser Sync
- Compact strings (`">Z and |X"`) lower directly into `SelectorExpr` at parse time — one evaluator in `parcad-occt`.
- Legacy `EdgeQuery` objects without `selector-v2` lower through `compat.rs` into `SelectorExpr` preserving legacy global-extrema behavior when `on` is absent.
- `check_query_shape` stays strict (`deny_unknown_fields` + synonym hints), driven by one shared schema corpus (`eval/selectors.json`).
- **Acceptance gate:** All legacy selector cases pass unchanged; new eval cases cover `faces()`, `faces().edges()`, `shell({ open })`, `any` joint-corner fillet, tilted-frame selectors, and `not` + `at` scoped extrema.

---

### Phase 3: Kernel-Resolved `FrameRef` (Closing the JS-vs-Kernel Split Brain) — **DONE (2026-12-20)**
**Goal:** Stop limiting `.face()`, `.in()`, `.anchor()`, and `.mate()` to primitives tracked in TypeScript. Let them work after **any** operation (booleans, fillets, lofts, sweeps, shells) via kernel-resolved `FrameRef`, while keeping the eager numeric fast-path (`Site` / `LocalFace` / `HullPart` / `moveHull`) for pure primitives so existing scripts reading coordinates in JS stay 100% compatible.

```mermaid
flowchart LR
    subgraph Today["Today (Split Brain)"]
        JS["dsl.ts computes Site / LocalFace / Hull<br/>Works on box(), BREAKS after union() / cut() / fillet()"]
        G1["JSON Graph<br/>only has numeric Translate / Rotate"]
        K1["OCCT Kernel<br/>never knows why a shape was placed there"]
        JS --> G1 --> K1
    end

    subgraph V2["Phase 3 Target (Unified IR)"]
        DSL2["dsl.ts builds symbolic FrameRef<br/>(or eager numeric Frame on pure primitives)"]
        G2["JSON Graph carries FrameRef + Op::Place / Op::DefineAnchor"]
        K2["OCCT Kernel resolves FrameRef on exact B-rep<br/>Works after union, cut, fillet, loft, sweep!"]
        DSL2 --> G2 --> K2
    end
```

#### Implemented Design
- Added `FrameRef` (`crates/parcad-core/src/frame_ref.rs`, feature-gated under `"frame-ref"`):
  - `World { origin, x, y, z }` (literal orthonormal frame)
  - `OfFace { shape: NodeId, selector: FaceSelector, expect? }` (kernel evaluates the Phase 2 face selector and computes exact face centroid, outward normal, canonical tangent X/Y, and exact face boundary for `.edge(side)`)
  - `Anchor { shape: NodeId, name: String }` (kernel-propagated named anchor carried across transforms, booleans, fillets, chamfers, shells, trims, and placements)
  - `ShapeFrame { shape: NodeId }` (shape's carried coordinate frame in OCCT)
  - `Transform { base, at?, edge?, tilt?, turn?, flip?, over?, facing?, reach? }` (`over` accepts either a world `[x, y, z]` point or another `FrameRef`)
- Added `Op::Place { child: NodeId, target: FrameRef, anchor: PlacementAnchor }` (`Origin`, exact `bounds_optimal()` `BoxSides`, or `MateFrame`) and `Op::DefineAnchor { child: NodeId, name: String, frame: FrameRef }`, wired into `Doc::children_of`, `Doc::topo_order`, `Doc::subtree_key`, `BuildCache`, selector `in:` frames, and `turns`/`slides` motion checks.
- Dual-mode `Frame` in `app/src/dsl/` keeps eager numeric evaluation for pure primitives (zero breakage for existing scripts reading `.origin`/`.toLocal()`/`.toWorld()`/`.reach()`), while `.faces(...).frame()`, post-boolean `.face()`, `.over(otherFrame)`, post-cut/fillet `.in(frame, anchor)`, `.mate()`, and symbolic `.anchor()` emit `FrameRef` / `Op::Place` / `Op::DefineAnchor` seamlessly.
- **Backward compat:** Primitives keep their eager numeric `Site` / `HullPart` / `moveHull` fast-path so existing scripts reading `frame.origin` / `.toLocal()` / `.toWorld()` / `.reach()` in JS continue to work unchanged; shapes without a JS hull or with symbolic frames (after `union`/`cut`/`loft`/`fillet`/`shell`/`place`) resolve cleanly in the kernel through `Op::Place` and `FrameRef`.
- **Acceptance gate:** `board-case.js` and tilted-deck assemblies work with post-boolean `.face()` and `.in(..., "bottom")`; closed-form `eval/cases/` cover `Op::Place`, `Op::DefineAnchor`, stepped/coplanar union refusals, `board-case`, and tilted deck; full `tools/check.sh` (including release worker and full corpus) passes green.

---

### Phase 4: Orthogonal Core `Op` Cleanup & High-Value Geometry Gaps — **DONE (2026-12-25)**
**Goal:** Strengthen core mechanical modeling while keeping `Op` clean and orthogonal.

#### Phase 4A: 2D Regions with Holes & Composable Multi-Body Groups — **DONE (2026-12-25)**
1. **2D Regions with Holes (`extrude({ outer, holes: [...] }, height)`)**
   - Extended `Op::Extrude` backward-compatibly with `#[serde(default, skip_serializing_if = "Vec::is_empty")] holes: Vec<Vec<SectionEntry>>`, feature-gated under `"extrude-holes"` (stamped only when `holes` is non-empty).
   - Added `ParcadFaceWithHoles` (`BRepBuilderAPI_MakeFace` + `ShapeFix_Face` + exact `BRepExtrema_DistShapeShape` / `BRepClass_FaceClassifier` validation) in `vendor/opencascade`: normalizes outer CCW / inner CW orientations, refuses holes outside or touching/crossing the outer boundary, refuses overlapping or nested holes naming the offending holes, refuses `draft != 0` with holes, verifies closed-form face area, and preserves `FaceMakers` + tags onto cylindrical/planar hole walls for `faces()` and `.fillet()`.
2. **Composable Multi-Body Groups (`group({ ... })` / `Op::Group` + `Op::GroupMember`)**
   - Added `Op::Group` and `Op::GroupMember` feature-gated under `"composable-groups"` (integrating cleanly with return-tree `"body-groups"` / `NamedBody::group` without colliding).
   - Supports `.at()`, `.translate()`, `.rotate()`, `.mirror()`, `.scale()`, `.in()` (exact combined-bounds `BoxSides` placement), `.mate()`, `.anchor()`, `.anchors()`, `.frame()`, `.body()`, `.bodies()`, nested groups, and `importPart()` (`.group()` on multi-body imports or returning a `Group`), while keeping bodies unfused with distinct materials, `.bought()` / `.made()` / `.printedUp()` / `.reference()` marks, `between_bodies` clearances, and per-body / group checks. Refuses single-solid ops (`.fillet()`, `.chamfer()`, `.shell()`, `.offset()`, booleans) at both DSL and core-validation boundaries naming the group's bodies.

#### Phase 4B: Relative Positioning Ergonomics, Selector-Based Split Pieces, DFM Boundary & `treat_before_cuts` Audit — **DONE (2026-12-25)**
3. **Relative Positioning Ergonomics on Top of `FrameRef`**
   - Added `frame.toward(target, options?)` and `frame.awayFrom(target, options?)` (eager numeric fast-path in JS + symbolic `FrameRef::Transform { aim }` in OCCT, feature-gated under `"frame-aim"`), supporting world points or numeric/symbolic `Frame`s, deterministic `faceFrame()` tangent axes with optional `{ up }` roll lock, and clear zero-distance / parallel-`up` refusals.
   - Extended `Shape.mate` and `Group.mate` (backward-compatibly preserving 2-arg calls) with optional `{ gap, turn, flush }` options (`gap` along `+target.z`, `turn` around `+target.z`, `flush: true` aligning `mine.z -> +target.z`), backed by `PlacementAnchor::MateFrame` fields feature-gated under `"mate-options"` when non-default.
4. **Selector-Based Split Piece Selection (`Op::SelectBody` / `shape.piece(query)`)**
   - Added `Op::SelectBody` (`crates/parcad-core/src/select_body.rs`, `crates/parcad-occt/src/backend/ops/select_body.rs`, feature-gated under `"select-body"`) to pick ONE solid from a multi-piece compound by `{ at, in, size: "largest" | "smallest", nearest }` using exact B-rep volume and centroid properties, preserving `FaceMakers` and `TreatmentFeatures` via OCCT `IsSame`, refusing ties/single-solid/empty inputs clearly, and refusing `Op::Group` pointing to `.body("name")`.
   - Kept legacy `Op::Piece` / `shape.pieces(count)` 100% backward-compatible while recommending `shape.piece(query)` in `read_docs`.
5. **DFM Boundary & `treat_before_cuts` Audit**
   - **DFM Boundary:** Extracted `BridgeHoles` and `TeardropHoles` lowering out of `crates/parcad-occt/src/backend/ops/treatments.rs` into dedicated `crates/parcad-occt/src/backend/dfm.rs`. Architectural rule (documented in `crates/parcad-core/src/graph.rs` and `backend/dfm.rs`): **new manufacturing-process passes belong in `backend/dfm` or compose over face/hole selectors + standard booleans rather than adding new core B-rep `Op` variants.**
   - **`treat_before_cuts` Audit (`crates/parcad-occt/src/backend/treatment.rs`):** Verified interactions with Phase 2 `SelectorExpr`/`faces()` and Phase 3 `FrameRef`/`KernelAnchors`/`FaceMakers`. Confirmed `cuts_under` stops at `Op::DefineAnchor`/`Op::Place`/blended cuts (never bypassing post-cut anchors), `origin`'s anchors and `FaceMakers` propagate cleanly (`made_by_faults == []`), and fixed two edge cases: (a) edge-equivalence now checks start, midpoint, and end on pre-cut edges so perpendicular crossing edges cannot false-match, and (b) `node.tag` now records ONLY the treatment's generated edges in `by_source[tag]` (fixing over-broad `generatedBy` after `treat_before_cuts`) while keeping the post-cut tag out of `solids_by_source` during replayed cuts.

**Core v2 Summary:** Phases 0, 1, 2, 3, and 4 (4A + 4B) are complete — modular file-size-guarded codebase, exact OCCT curve/surface/adjacency bindings and unified `FaceMakers` lineage, composable `SelectorExpr` with first-class `faces()` and open-face `shell()`, kernel-resolved `FrameRef` / `Op::Place` / `Op::DefineAnchor` with aiming & mate options, 2D extruded profiles with holes, composable multi-body `group(...)`, selector-based `shape.piece(query)`, and an explicit DFM boundary — all with 100% backward compatibility for existing scripts and saved graphs.

---

## 5. Execution Ownership: Who Should Do Each Phase?

Not every phase needs maximum reasoning budget, and mixing mechanical file splitting with delicate OCCT C++ / B-rep history changes in the same session is how regressions sneak in.

| Phase | Nature of Work | Recommended Model / Effort | Can Run in Parallel? | Estimated Scope |
|---|---|---|---|---|
| **Phase 0**: Size ratchet + split `backend.rs` & `dsl.ts` | Mechanical refactor, zero semantic change, Rust/TS module wiring | **High** (e.g. Gemini High / Sonnet / Opus) | First (unblocks everything else) | 1–2 sessions |
| **Phase 1A**: Exact OCCT bindings (`BRepAdaptor_Curve`/`Surface`, `MapShapesAndAncestors`) | C++ FFI (`cxx`/OCCT headers), memory/lifetime safety, OCCT edge cases | **XHigh** (deep kernel/C++ reasoning) | After Phase 0 | 1–2 sessions |
| **Phase 1B**: Collapse `EdgeLineage` into `FaceMakers` + `Edge::identity()` | Subtle B-rep history tracking across booleans, unify, transforms, cache renumbering | **XHigh** (high risk of subtle lineage regressions) | Right after 1A | 1–2 sessions |
| **Phase 2**: Unified `SelectorExpr` AST + First-Class `faces()` + Frame-aware queries + `shell({ open })` + `compat.rs` | Language/AST design, serde + TS parity, OCCT `BRepOffsetAPI_MakeThickSolid`, compat tests | **XHigh** for AST + kernel + `compat.rs`; **High** for DSL/editor/docs wiring | After Phase 1 | 2–3 sessions |
| **Phase 3**: Kernel-resolved `FrameRef` + `Op::Place` / `Op::Mate` | IR design, bridging eager JS frames & symbolic kernel frames cleanly | **XHigh** (tricky boundary design + transform math) | After Phase 2 (needs `FaceSelector`) | 2 sessions |
| **Phase 4**: 2D Regions with Holes + Composable `Op::Group` + DFM boundary | Well-understood OCCT (`BRepBuilderAPI_MakeFace` inner wires) & graph traversal | **High** (each sub-item independent) | Sub-items parallelizable after Phase 0/2 | 2–3 sessions |

### Why this split works
- **Never put Phase 0 and Phase 1–2 in the same PR.** A pure mechanical split with `tools/check.sh` green gives you an exact golden baseline before touching any geometry or lineage logic.
- **Put XHigh on the three places where silent bugs hide:**
  1. C++ OCCT bindings & `FaceMakers` unification (Phase 1)
  2. `SelectorExpr` + `compat.rs` backward-compat semantics + open `Shell` (Phase 2)
  3. Symbolic `FrameRef` vs eager JS `Frame` boundary (Phase 3)
- **Use High for Phase 0 and Phase 4**, plus editor/docs/test expansion — fast, disciplined, and verified by `tools/check.sh` + `parcad-eval` at every step.

---

## 6. Verification Checklist (Every Phase)

1. `tools/check-file-sizes.sh` passes (ratchet never loosens; no new file > 800 LOC).
2. `tools/check.sh` passes across all three lanes (`release` + `iterate` + `light` + full `parcad-eval` corpus).
3. Every existing script in `examples/` and `eval/cases/` produces the same measured geometry (within existing tolerances) without modification.
4. New capabilities are held to independent closed forms in `eval/cases/` and real agent trials in `eval/field/`.
