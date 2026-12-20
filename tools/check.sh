#!/usr/bin/env bash
#
# Everything that has to be true before a change lands, in the one order that
# works. Run it bare for the full pass, or `--fast` to skip the corpus.
#
#     tools/check.sh              # build, unit tests, the relay and the edge, the browser host, worker, eval corpus
#     tools/check.sh --fast       # everything but the corpus (7 s warm, 16 s after a kernel edit)
#
# The full pass runs three lanes at once: `release` builds what ships, with
# LTO, and runs the corpus on that worker; `iterate` runs every test; `light`
# the frontend and the browser host. The order inside each lane is not arbitrary:
#
#   * A worker is built *after* anything that selects `parcad-occt` without
#     `--features kernel`: that builds the crate without its binary target, and
#     cargo then deletes the `parcad-occt-worker` it finds next to it — every
#     case in the corpus turns to SKIP, which reads exactly like a pass. See the
#     gotcha of the same name in docs/GOTCHAS.md.
#   * The corpus runs last because it is the only step that needs the release
#     worker, and it finds it beside its own executable in target/release.
#   * `field/selftest.py` is in both paths and costs nothing: it runs no model
#     and touches no network, it only regrades recorded transcripts.
set -euo pipefail
cd "$(dirname "$0")/.."

fast=0
case "${1:-}" in
  --fast) fast=1 ;;
  "") ;;
  *) echo "usage: tools/check.sh [--fast]" >&2; exit 2 ;;
esac

# Each step announces how long the run has been going. The release build and the
# worker relink each emit nothing for over a minute, so an elapsed count is the
# only thing distinguishing "still linking" from "wedged".
started=$(date +%s)
step() { printf '\n\033[1m== %s\033[0m \033[2m(%ss)\033[0m\n' "$1" "$(($(date +%s) - started))"; }

# A clone has no app/node_modules, and the editor-side tests import CodeMirror.
# Without this the first gate a contributor runs dies inside bun's resolver.
need_frontend_deps() {
  [ -d app/node_modules ] || {
    echo "app/node_modules is missing. Run: (cd app && bun install --frozen-lockfile)" >&2
    exit 1
  }
}

# The relay and the edge run under `wrangler dev`, so each needs its own install.
need_relay_deps() {
  for worker in relay edge; do
    [ -d "$worker/node_modules" ] || {
      echo "$worker/node_modules is missing. Run: (cd $worker && bun install --frozen-lockfile)" >&2
      exit 1
    }
  done
}

if [ "$fast" = 1 ]; then
  need_frontend_deps

  # The kernel crates only. `parcad-host` and `parcad-app` are left out on
  # purpose: the host's test binary is slow to link and one of its tests sleeps
  # 5 s by design (the sandbox's endless-script timeout), which together are
  # the whole difference between a 0.3 s loop and a 6 s one. The CLI depends on
  # the host, so its library is still compiled here; only its tests are not.
  # One cargo invocation, not a build followed by a test: `cargo test` builds
  # every lib and bin it needs anyway, and a separate `cargo build` only adds a
  # second link of the same crates.
  # Not --release: that profile is LTO'd and non-incremental on purpose, which
  # is right for the thing that runs and wrong for the thing you run every few
  # minutes. The `test` profile is incremental at opt-level 2 (see Cargo.toml),
  # so the tests still execute in hundredths of a second.
  step "cargo test -p parcad-core -p parcad-occt -p parcad-cli"
  cargo test --locked -p parcad-core -p parcad-occt -p parcad-cli

  step "app: tsc, bun test"
  (cd app && bun x tsc --noEmit && bun test src)

  # read_docs serves these files under a per-reply size cap, and a new heading
  # in one grows every reply; on 2026-11-09 only pre-push caught it.
  served="app/src/dsl.ts app/src/dsl docs/DSL_GAPS.md docs/GOTCHAS.md docs/OP_ROADMAP.md docs/styles/field-instrument.md"
  # shellcheck disable=SC2086
  if [ -n "$(git status --porcelain -- $served)" ]; then
    step "cargo test -p parcad-host --lib docs:: (a file read_docs serves changed)"
    cargo test --locked -p parcad-host --lib docs::
  fi

  step "file sizes"
  tools/check-file-sizes.sh

  step "field/selftest.py"
  field/selftest.py

  step "packaging/check_plugins.py --strict"
  packaging/check_plugins.py --strict

  # No worker here. Building it recompiles parcad-occt under `--features kernel`
  # and relinks 26 MB of statically-bound OpenCASCADE, which is most of a
  # kernel-edit iteration — and nothing in this path runs geometry. The corpus
  # needs it; the corpus is not in this path.
  printf '\n\033[1mok\033[0m — kernel only, no worker, no corpus. Run tools/check.sh before pushing.\n'
  exit 0
fi

need_frontend_deps
need_relay_deps

# The iterate lane links the OpenCASCADE the release profile built instead of
# compiling a second one. On a cold checkout this is the five-minute step.
step "opencascade, release"
# A worktree given another checkout's install builds none: cargo's out_dir is then empty.
occt=${PARCAD_OCCT_PREBUILT:-}
[ -n "$occt" ] || occt=$(cargo build --locked --release -p opencascade-sys --message-format=json |
  jq -r 'select(.reason == "build-script-executed" and (.package_id | test("occt-sys"))) | .out_dir')
[ -d "$occt/include" ] || { echo "no OpenCASCADE install at '${occt:-the release profile}': PARCAD_OCCT_PREBUILT, when set, names a finished target/release/build/occt-sys-*/out" >&2; exit 1; }

# Three lanes at once. Cargo locks each profile's directory separately, so the
# release lane's single-threaded LTO links overlap the iterate lane's compiling.
# Nothing shipped is built in iterate; it is release's opt-level without LTO,
# so the tests, the timing ones included, run optimised.
release_lane() {
  lane_step "cargo build --locked --release"
  cargo build --locked --release

  lane_step "relay"
  (cd relay && bun x tsc --noEmit && bun test test)

  # In front of the release `parcad serve` just built, as `--hosted` with a pass.
  lane_step "edge"
  (cd edge && bun x tsc --noEmit && PARCAD_BIN="$PWD/../target/release/parcad" bun test test)

  # After `cargo build`, which builds parcad-occt without its binary target and
  # so deletes a worker it finds beside it. See docs/GOTCHAS.md.
  lane_step "tools/build-worker.sh --release"
  tools/build-worker.sh --release

  # Last, on the worker that ships: the only step that needs it.
  lane_step "eval corpus"
  cargo run -q --locked --release -p parcad-eval
}

iterate_lane() {
  export PARCAD_OCCT_PREBUILT="$occt"

  # `occt-sys` is excluded because selecting it builds its build script as a
  # second unit, whose run *is* the OpenCASCADE compile: 7 GB and five minutes
  # for a crate with no tests. See docs/GOTCHAS.md.
  lane_step "cargo test --profile iterate"
  cargo test --locked --profile iterate --workspace --exclude occt-sys

  lane_step "tools/build-worker.sh"
  tools/build-worker.sh
  # Out of target/: the workspace run below selects parcad-occt without
  # `kernel`, and cargo deletes the worker beside it.
  cp target/iterate/parcad-occt-worker "$logs/"

  # The kernel's own tests run in-process against OpenCASCADE.
  lane_step "cargo test --profile iterate -p parcad-occt --features kernel --lib"
  cargo test --locked --profile iterate -p parcad-occt --features kernel --lib

  # The host tests that need geometry are `#[ignore]`d, because the run above
  # has no worker. The same selection as that run, so nothing recompiles: a
  # different one unifies features differently and builds parcad-host again.
  lane_step "cargo test --profile iterate -- --ignored"
  PARCAD_OCCT_WORKER="$logs/parcad-occt-worker" \
    cargo test --locked --profile iterate --workspace --exclude occt-sys --lib --bins --tests -- --ignored
}

light_lane() {
  lane_step "app: tsc, bun test"
  (cd app && bun x tsc --noEmit && bun test src)

  lane_step "file sizes"
  tools/check-file-sizes.sh

  lane_step "field/selftest.py"
  field/selftest.py

  lane_step "packaging/check_plugins.py --strict"
  packaging/check_plugins.py --strict

  # Nothing else here compiles the browser host, where a cfg can hide a module another still names.
  emsdk="${EMSDK:-$PWD/../emsdk}"
  # A worktree's ../ is .claude/worktrees: look beside the checkout it belongs to.
  [ -f "$emsdk/emsdk_env.sh" ] || emsdk="${EMSDK:-$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/../emsdk}"
  if [ -f "$emsdk/emsdk_env.sh" ]; then
    lane_step "cargo check: the browser host, wasm32-unknown-emscripten"
    (
      set +u
      source "$emsdk/emsdk_env.sh" >/dev/null 2>&1
      BINDGEN_EXTRA_CLANG_ARGS_wasm32_unknown_emscripten="--sysroot=$emsdk/upstream/emscripten/cache/sysroot" \
        CARGO_TARGET_DIR="$PWD/target/wasm-check" \
        cargo check --locked --release --target wasm32-unknown-emscripten -p parcad-wasm-host --bin parcad-wasm-host
    )
  else
    lane_step "the browser host: SKIPPED, no Emscripten SDK at \$EMSDK or ../emsdk"
  fi
}

# Each lane writes its own log; the terminal gets every lane's steps, and the
# log of the first lane to fail, which stops the others.
logs=$(mktemp -d "${TMPDIR:-/tmp}/parcad-check.XXXXXX")
exec 3>&2
lane_step() {
  local line
  line=$(printf '== %-8s %s (%ss)' "$lane" "$1" "$(($(date +%s) - started))")
  printf '\n%s\n' "$line"
  printf '\033[1m%s\033[0m\n' "$line" >&3
}

# Background jobs ignore SIGINT in a script, so Ctrl-C has to reach them by hand.
kill_tree() {
  local child
  for child in $(pgrep -P "$1"); do kill_tree "$child"; done
  kill -TERM "$1" 2>/dev/null || true
}
names=(release iterate light)
pids=()
stop_lanes() { [ ${#pids[@]} -gt 0 ] || return 0; for pid in "${pids[@]}"; do [ "$pid" = done ] || kill_tree "$pid"; done; }
trap 'stop_lanes; exit 130' INT TERM

printf '\n\033[2mlogs: %s\033[0m\n' "$logs"
for lane in "${names[@]}"; do
  ( set -euo pipefail; "${lane}_lane" ) >"$logs/$lane.log" 2>&1 &
  pids+=($!)
done

left=${#names[@]}
while [ "$left" -gt 0 ]; do
  for i in "${!names[@]}"; do
    pid=${pids[$i]}
    [ "$pid" = done ] && continue
    kill -0 "$pid" 2>/dev/null && continue
    if wait "$pid"; then
      pids[$i]=done
      left=$((left - 1))
      printf '\033[1m== %-8s done\033[0m \033[2m(%ss)\033[0m\n' "${names[$i]}" "$(($(date +%s) - started))"
    else
      pids[$i]=done
      stop_lanes
      printf '\n\033[1;31m== %s lane FAILED\033[0m — the last of %s:\n\n' "${names[$i]}" "$logs/${names[$i]}.log" >&2
      tail -n 80 "$logs/${names[$i]}.log" >&2
      exit 1
    fi
  done
  sleep 1
done

rm -rf "$logs"
printf '\n\033[1mall green\033[0m \033[2m(%ss)\033[0m\n' "$(($(date +%s) - started))"
