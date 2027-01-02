#!/usr/bin/env bash
#
# Everything that has to be true before a change lands, in the one order that
# works. Run it bare for the full pass, `--no-corpus` for non-geometry changes,
# or `--fast` for the everyday edit loop.
#
#     tools/check.sh              # release binaries, tests, relay/edge, browser host, worker, eval corpus
#     tools/check.sh --no-corpus  # everything except the release build and the eval corpus
#     tools/check.sh --fast       # every test that needs no worker, editor tests, file sizes, selftest, plugins (parallel)
#
# The full pass runs three lanes at once: `release` builds what ships and runs
# the corpus on that worker; `iterate` runs every test; `light` runs the
# frontend and the browser host. The order inside each lane is not arbitrary:
#
#   * A worker is built *after* anything that selects `parcad-occt` without
#     `--features kernel`: that builds the crate without its binary target, and
#     cargo then deletes the `parcad-occt-worker` it finds next to it — every
#     case in the corpus turns to SKIP, which reads exactly like a pass. See the
#     gotcha of the same name in docs/DEV_GOTCHAS.md.
#   * The corpus runs last because it is the only step that needs the release
#     worker, and it finds it beside its own executable in target/release.
#   * `field/selftest.py` is in every path and costs nothing: it runs no model
#     and touches no network, it only regrades recorded transcripts.
set -euo pipefail
cd "$(dirname "$0")/.."

mode="full"
case "${1:-}" in
  --fast) mode="fast" ;;
  --no-corpus) mode="no-corpus" ;;
  "") ;;
  *) echo "usage: tools/check.sh [--fast|--no-corpus]" >&2; exit 2 ;;
esac

# One check of a kind at a time on this machine, and none of content that has passed.
# A CI runner has nobody to share with, and Windows has no fcntl to share by.
if [ -z "${PARCAD_CHECK_TURN:-}" ] && [ -z "${CI:-}" ] && python3 -c 'import fcntl' 2>/dev/null; then
  exec python3 tools/check-turn.py "$mode" tools/check.sh "$@"
fi

# shellcheck source=tools/occt-cache.sh
source tools/occt-cache.sh
# Export PARCAD_OCCT_PREBUILT immediately when cached so no lane can ever
# accidentally trigger a 5-minute OCCT CMake build.
occt_cache_resolve || true

started=$(date +%s)
# Every step that compiles the workspace selects this and only this: docs/DEV_GOTCHAS.md.
# `check-shares` and `bucket` are off in every build but the server's, so they are tested here or nowhere.
workspace=(--workspace --exclude occt-sys --features parcad-cli/check-shares,parcad-cli/bucket)
step() { printf '\n\033[1m== %s\033[0m \033[2m(%ss)\033[0m\n' "$1" "$(($(date +%s) - started))"; }

# Use cargo-nextest when installed (parallel test binaries, skips empty doctest
# passes), falling back to cargo test on machines/CI without it.
use_nextest=0
if [ "${PARCAD_NO_NEXTEST:-0}" != "1" ] && command -v cargo-nextest >/dev/null 2>&1; then
  use_nextest=1
fi

# Run tests under the iterate profile (fast compile, optimised execution, shared
# with the full gate so --fast warms the same target/iterate cache and never
# builds a separate multi-GB target/debug tree).
# Usage: run_tests [--ignored] <cargo test / nextest args...>
run_tests() {
  local ignored=0
  if [ "${1:-}" = "--ignored" ]; then
    ignored=1
    shift
  fi
  if [ "$use_nextest" = 1 ]; then
    if [ "$ignored" = 1 ]; then
      cargo nextest run --locked --cargo-profile iterate --no-tests=pass --run-ignored ignored-only "$@"
    else
      cargo nextest run --locked --cargo-profile iterate --no-tests=pass "$@"
    fi
  else
    if [ "$ignored" = 1 ]; then
      cargo test --locked --profile iterate "$@" -- --ignored
    else
      cargo test --locked --profile iterate "$@"
    fi
  fi
}

# A clone has no app/node_modules, and the editor-side tests import CodeMirror.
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

# Removes builds of past versions, never what the next build needs: tools/prune-target.sh.
auto_prune() {
  if [ "${PARCAD_NO_AUTO_PRUNE:-0}" != "1" ] && [ -x tools/prune-target.sh ]; then
    tools/prune-target.sh --auto "${PARCAD_TARGET_CAP_GB:-12}" || echo "prune-target failed; the checks themselves passed" >&2
  fi
}

# Choose corpus parallelism: ~75% of logical cores (e.g. 10 on a 14-core M4 Pro)
# unless overridden by PARCAD_EVAL_JOBS.
eval_jobs() {
  if [ -n "${PARCAD_EVAL_JOBS:-}" ]; then
    printf '%s\n' "$PARCAD_EVAL_JOBS"
    return
  fi
  local ncpu
  ncpu=$(getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)
  local j=$(( (ncpu * 3) / 4 ))
  [ "$j" -lt 1 ] && j=1
  printf '%s\n' "$j"
}

# Lane runner shared by --fast, --no-corpus, and full modes.
# Each lane writes its own log; the terminal gets every lane's steps, and the
# log of the first lane to fail, which stops the others.
run_lanes() {
  local names=("$@")
  local pids=()
  local logs
  logs=$(mktemp -d "${TMPDIR:-/tmp}/parcad-check.XXXXXX")
  exec 3>&2

  lane_step() {
    local line
    line=$(printf '== %-8s %s (%ss)' "$lane" "$1" "$(($(date +%s) - started))")
    printf '\n%s\n' "$line"
    printf '\033[1m%s\033[0m\n' "$line" >&3
  }

  kill_tree() {
    local child
    for child in $(pgrep -P "$1" 2>/dev/null || true); do kill_tree "$child"; done
    kill -TERM "$1" 2>/dev/null || true
  }

  stop_lanes() {
    [ ${#pids[@]} -gt 0 ] || return 0
    for pid in "${pids[@]}"; do [ "$pid" = done ] || kill_tree "$pid"; done
  }
  trap 'stop_lanes; rm -rf "$logs"; exit 130' INT TERM

  printf '\n\033[2mlogs: %s\033[0m\n' "$logs"
  local lane
  for lane in "${names[@]}"; do
    ( set -euo pipefail; "${lane}_lane" ) >"$logs/$lane.log" 2>&1 &
    pids+=($!)
  done

  local left=${#names[@]} i pid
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
    sleep 0.2
  done

  rm -rf "$logs"
}

fast_rust_lane() {
  # The selection the push check compiles, so a push finds it built. It links
  # OpenCASCADE, so without a ready one only the kernel crates below are tested.
  if [ -n "${PARCAD_OCCT_PREBUILT:-}" ]; then
    lane_step "test (iterate): workspace"
    run_tests "${workspace[@]}"
    return
  fi

  # Kernel crates only (`parcad-host` tests and `parcad-app` are left to the
  # full / --no-corpus pass), built in `iterate` so --fast warms target/iterate
  # instead of maintaining a separate target/debug tree.
  lane_step "test (iterate): parcad-core, parcad-occt, parcad-cli"
  run_tests -p parcad-core -p parcad-occt -p parcad-cli

  # read_docs serves these files under a per-reply size cap, and a new heading
  # in one grows every reply; on 2026-11-09 only pre-push caught it.
  local served="app/src/dsl.ts app/src/dsl docs/DSL_GAPS.md docs/GOTCHAS.md docs/OP_ROADMAP.md docs/styles/field-instrument.md"
  # shellcheck disable=SC2086
  if [ -n "$(git status --porcelain -- $served)" ]; then
    lane_step "test (iterate): parcad-host --lib docs:: (a file read_docs serves changed)"
    run_tests -p parcad-host --lib docs::
  fi
}

fast_front_lane() {
  lane_step "app: tsc, bun test"
  (cd app && bun x tsc --noEmit && bun test src)

  lane_step "site: bun test"
  (cd site && bun test test)

  lane_step "file sizes"
  tools/check-file-sizes.sh

  lane_step "CLAUDE.md: size, and files that exist"
  tools/check-agent-docs.py

  lane_step "cited sections exist"
  tools/check-doc-citations.py

  lane_step "field/selftest.py"
  field/selftest.py

  lane_step "packaging/check_plugins.py --strict"
  packaging/check_plugins.py --strict

  lane_step "packaging/release/test_release.py"
  packaging/release/test_release.py
}

if [ "$mode" = "fast" ]; then
  need_frontend_deps
  run_lanes fast_rust fast_front
  auto_prune
  printf '\n\033[1mok\033[0m — no worker, no corpus (%ss). GitHub runs those once this is on main.\n' "$(($(date +%s) - started))"
  exit 0
fi

light_lane() {
  lane_step "app: tsc, bun test"
  (cd app && bun x tsc --noEmit && bun test src)

  lane_step "site: bun test"
  (cd site && bun test test)

  lane_step "file sizes"
  tools/check-file-sizes.sh

  lane_step "CLAUDE.md: size, and files that exist"
  tools/check-agent-docs.py

  lane_step "cited sections exist"
  tools/check-doc-citations.py

  lane_step "field/selftest.py"
  field/selftest.py

  lane_step "packaging/check_plugins.py --strict"
  packaging/check_plugins.py --strict

  lane_step "packaging/release/test_release.py"
  packaging/release/test_release.py

  # Nothing else here compiles the browser host, where a cfg can hide a module another still names.
  local emsdk="${EMSDK:-$PWD/../emsdk}"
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

# The iterate worker, and the host tests that drive it: `#[ignore]`d, because a
# plain run has no worker. The workspace selection is the same as the run before
# it, so nothing recompiles.
kernel_worker() {
  lane_step "tools/build-worker.sh $*"
  tools/build-worker.sh "$@"
  # Out of target/: the workspace run below selects parcad-occt without
  # `kernel`, and cargo deletes the worker beside it.
  worker_dir=$(mktemp -d "${TMPDIR:-/tmp}/parcad-worker.XXXXXX")
  trap 'rm -rf "$worker_dir"' EXIT
  cp "${CARGO_TARGET_DIR:-target}/iterate/parcad-occt-worker" "$worker_dir/parcad-occt-worker"
}

host_tests_with_the_kernel() {
  lane_step "test (iterate): --ignored, with the worker"
  PARCAD_OCCT_WORKER="$worker_dir/parcad-occt-worker" \
    run_tests --ignored "${workspace[@]}" --lib --bins --tests
}

host_lane() {
  # One package selection for every step: cargo unifies features over what is
  # selected, so another selection compiles our crates again. See docs/DEV_GOTCHAS.md.
  lane_step "test (iterate): workspace"
  run_tests "${workspace[@]}"

  lane_step "build (iterate): parcad"
  cargo build --locked --profile iterate "${workspace[@]}" --bin parcad

  lane_step "relay"
  (cd relay && bun x tsc --noEmit && bun test test)

  lane_step "edge"
  (cd edge && bun x tsc --noEmit && bun x tsc --noEmit -p spare && PARCAD_BIN="$PWD/../target/iterate/parcad" bun test test)

  kernel_worker --with-workspace
  host_tests_with_the_kernel
}

if [ "$mode" = "no-corpus" ]; then
  need_frontend_deps
  need_relay_deps
  occt_cache_ensure
  run_lanes host light
  auto_prune
  printf '\n\033[1mall green (no-corpus)\033[0m \033[2m(%ss)\033[0m\n' "$(($(date +%s) - started))"
  exit 0
fi

need_frontend_deps
need_relay_deps

# Resolve or build OpenCASCADE once into the content-addressed local cache
# (~200 MB), shared across profiles and worktrees.
step "opencascade"
occt_cache_ensure
echo "opencascade: $PARCAD_OCCT_PREBUILT"

# Three lanes at once. Cargo locks each profile's directory separately, so the
# release lane's LTO links overlap the iterate lane's compiling.
release_lane() {
  # Build only the release binaries this gate actually runs (parcad-cli for edge
  # tests and parcad-eval for the corpus); parcad-app is already compiled and
  # tested in iterate_lane, and built in release by release.yml / `tauri build`.
  # Include parcad-app when app/src-tauri has local edits or PARCAD_CHECK_APP_RELEASE=1.
  local pkgs=(-p parcad-cli -p parcad-eval)
  if [ "${PARCAD_CHECK_APP_RELEASE:-0}" = "1" ] || [ -n "$(git status --porcelain -- app/src-tauri)" ]; then
    pkgs+=(-p parcad-app)
  fi
  lane_step "cargo build --locked --release ${pkgs[*]}"
  cargo build --locked --release "${pkgs[@]}"

  lane_step "relay"
  (cd relay && bun x tsc --noEmit && bun test test)

  # In front of the release `parcad serve` just built, as `--hosted` with a pass.
  lane_step "edge"
  (cd edge && bun x tsc --noEmit && bun x tsc --noEmit -p spare && PARCAD_BIN="$PWD/../target/release/parcad" bun test test)

  # After `cargo build`, which builds parcad-occt without its binary target and
  # so deletes a worker it finds beside it. See docs/DEV_GOTCHAS.md.
  lane_step "tools/build-worker.sh --release"
  tools/build-worker.sh --release

  # Last, on the worker that ships: the only step that needs it.
  local jobs
  jobs=$(eval_jobs)
  lane_step "eval corpus (--jobs $jobs)"
  # The binary built above: `cargo run -p parcad-eval` is another selection and
  # compiles it, the core and the kernel's host half again.
  "${CARGO_TARGET_DIR:-target}/release/parcad-eval" --jobs "$jobs"
}

iterate_lane() {
  # `occt-sys` is excluded because selecting it builds its build script as a
  # second unit, whose run *is* the OpenCASCADE compile. See docs/DEV_GOTCHAS.md.
  lane_step "test (iterate): workspace"
  run_tests "${workspace[@]}"

  kernel_worker

  # The kernel's own tests run in-process against OpenCASCADE.
  lane_step "test (iterate): parcad-occt --features kernel --lib"
  run_tests -p parcad-occt --features kernel --lib

  host_tests_with_the_kernel
}

run_lanes release iterate light
auto_prune
printf '\n\033[1mall green\033[0m \033[2m(%ss)\033[0m\n' "$(($(date +%s) - started))"
