# Core v2: what was decided

The plan of 2026-12-20 for selectors, face lineage, frames and file sizes. All of
its phases are built (2026-12-20 to 2026-12-25), so this keeps only the decisions
that still bind and what was planned and not built. The plan as written is in git:
`git show 90d87c4d:docs/CORE_V2_PLAN.md`.

## What it built

One selector tree over faces, edges and vertices (`selector_expr.rs`), with
`any`, `faces()` and frame-relative directions; one record of which node made each
face (`FaceMakers`), by the kernel's own identity rather than by rounded
coordinates; `FrameRef` and `Op::Place`, so a shape can be placed on a face of a cut
or united part; `shell(t, { open })`, holes in an `extrude`, `group()` and
`piece()`. The reference is `app/src/dsl/`; the shape of the code is in
[ARCHITECTURE.md](ARCHITECTURE.md).

## What still binds

- **No saved part may break.** An old script or graph builds the same part. The
  old forms are lowered into the new tree at one door,
  `crates/parcad-core/src/compat.rs`, before the kernel sees them, and the kernel
  has one evaluator. Old extrema semantics are kept there on purpose.
- **`read_docs` teaches only the current form.** The old ones stay callable, and
  a small edit to an old part is never answered with advice to modernise it.
- **A new construct carries a feature id**, so an older host refuses it by name
  (ARCHITECTURE.md, "A graph says what it needs").
- **Numbers known in the script stay numbers.** A frame on a primitive is computed
  in JavaScript, so a script can read its coordinates; only a frame on a built face
  waits for the kernel.
- **A printing trick is not a core operation.** New ones go in
  `crates/parcad-occt/src/backend/dfm.rs`, or compose over selectors and booleans.
- **No file grows past its ceiling.** `tools/check-file-sizes.sh` holds 650 lines
  of code, 900 for tests; `tools/file-size-ratchet.txt` may only shrink.

## Planned, not built

- **A migration helper**: `parcad migrate part.js` and an MCP tool that rewrite old
  selectors in the current form and prove the part is the same (volume, bounds,
  counts and checks) before offering the change. Nobody has asked for it.
