# The kernel: OpenCASCADE in a worker process

Read with the root [CLAUDE.md](../../CLAUDE.md).

- **OCCT is wrong quietly.** `BRepCheck` passes invalid shapes. Every op checks its own
  result against something independent (a closed form, a containment box, a count) and
  refuses otherwise. [docs/VALIDITY_CHECKS.md](../../docs/VALIDITY_CHECKS.md) says what
  each check catches.
- **Search [docs/DEV_GOTCHAS.md](../../docs/DEV_GOTCHAS.md) and
  [docs/GOTCHAS.md](../../docs/GOTCHAS.md) for the operation before debugging it.**
  A refusal, a crash or a wrong volume has usually been met before.
- **The worker is a subprocess because OCCT can segfault or hang.** It refuses a host of
  another profile or other sources and names the rebuild: run `tools/build-worker.sh`.
- **Never switch OpenCASCADE to CMake's `Release`.** It defines `No_Exception`, which turns
  the errors we catch into undefined behaviour. `cmake/occt-toolchain.cmake` forces `-O2`
  inside Debug instead; `-O0` gives the same geometry about five times slower.
- `examples/` holds the measuring programs: `validity_audit`, `volume_survey`,
  `mesh_deviation`, `provenance_audit`, `side_by_side` and more. Each says in its header
  how to run it. Look there before writing another.
- Work spread over threads must give the reply one thread gives. `side_by_side` compares them.
- The wrapper is `vendor/opencascade`; changes to OCCT itself are patches in
  `vendor/occt-sys/patches/`. Record both in the `PARCAD-CHANGES.md` beside them.
