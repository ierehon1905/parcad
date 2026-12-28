#!/usr/bin/env bash
# Build the B-rep kernel worker and put it where the host will look for it.
#
#     tools/build-worker.sh             # the iterate profile: the local loop
#     tools/build-worker.sh --release   # what the corpus, benchmarks and bundles run
#     tools/build-worker.sh --with-workspace   # iterate, reusing what a workspace build compiled
#
# The worker is a separate process on purpose — see crates/parcad-occt/src/host.rs
# — and always optimised: OCCT behind a debug-profile Rust half is slow enough
# to feel broken, and this binary contains no code we step through. Both
# profiles share release's opt-level; iterate drops the LTO and single codegen
# unit that make a release relink slow (see Cargo.toml).
#
# A worker serves only a host of its own sources, and a release worker only a
# release host (protocol::BuildId), so each profile's worker is installed only
# beside the hosts it can serve: iterate beside target/iterate and target/debug,
# release beside target/release and into the bundle's sidecar.
#
# `cargo build -p parcad-occt` alone is not enough: without --features kernel the
# crate is just the host half and the binary is skipped entirely.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=tools/occt-cache.sh
source tools/occt-cache.sh

profile=iterate
select=(-p parcad-occt --features kernel)
case "${1:-}" in
  --release) profile=release ;;
  --with-workspace) select=(--workspace --exclude occt-sys --features parcad-occt/kernel,parcad-cli/check-shares,parcad-cli/bucket) ;;
  "") ;;
  *) echo "usage: tools/build-worker.sh [--release | --with-workspace]" >&2; exit 2 ;;
esac

# One OpenCASCADE across profiles and git worktrees, from tools/occt-cache.sh. On
# a miss cargo builds it and names the install it has just brought up to date: a
# search of target/ can find an older patch set's install and cache it as this one's.
# A release job in CI builds it in place, because release.yml keeps its own copy.
if [ "$profile" = release ] && [ -n "${CI:-}" ] && [ -z "${PARCAD_OCCT_PREBUILT:-}" ]; then
  echo "opencascade:      built here (CI keeps its own cache)"
else
  occt_cache_ensure
  echo "opencascade:      $PARCAD_OCCT_PREBUILT"
fi

cargo build --locked "${select[@]}" --profile "$profile" --bin parcad-occt-worker

# Where cargo put it: a CARGO_TARGET_DIR moves it out of this checkout's target/.
target=${CARGO_TARGET_DIR:-target}
triple=$(rustc -vV | awk '/^host: /{print $2}')
exe=""
case "$triple" in *windows*) exe=".exe" ;; esac
worker="$target/$profile/parcad-occt-worker$exe"
echo "worker built:     $worker ($(ls -la "$worker" | awk '{print $5" bytes"}'))"

if [ "$profile" = iterate ]; then
  # Beside the dev-profile hosts too: `tauri dev`, `cargo run`, `cargo test`.
  mkdir -p "$target/debug"
  cp "$worker" "$target/debug/"
  echo "worker installed: $target/debug/parcad-occt-worker$exe"
else
  # Where `tauri build` looks, which is not the same place or the same name. An
  # `externalBin` entry names the file without its target triple and the bundler
  # demands the file on disk carry one. It is gitignored.
  mkdir -p app/src-tauri/binaries
  cp "$worker" "app/src-tauri/binaries/parcad-occt-worker-$triple$exe"
  echo "sidecar staged:   app/src-tauri/binaries/parcad-occt-worker-$triple$exe"
fi

# Check OpenCASCADE actually got optimised.
#
# The `cmake` crate configures OCCT as a Debug build even under --release, so
# without the CXXFLAGS in .cargo/config.toml the entire geometry kernel compiles
# at -O0 and every boolean and fillet runs several times slower than it should.
# That is invisible — everything works, it is just slow — so it is worth an
# explicit check rather than trusting the config to have been read.
# A PARCAD_OCCT_PREBUILT install was compiled elsewhere; its flags live under
# its own build tree, not this checkout's target/.
flag_root="${PARCAD_OCCT_PREBUILT:+$PARCAD_OCCT_PREBUILT/build}"
flags=$(find ${flag_root:-$target/$profile/build/occt-sys/*/out/build} -name flags.make -path "*TKBO*" 2>/dev/null | head -1 || true)
if [ -z "$flags" ]; then
  # A Visual Studio build writes .vcxproj files, not flags.make.
  echo "opencascade:      optimisation not checked (no flags.make under the OCCT build)"
else
  if grep -q '^CXX_FLAGS =.*-O[123s]' "$flags"; then
    echo "opencascade:      optimised ($(grep -o -- '-O[123s]' "$flags" | head -1))"
  else
    echo
    echo "WARNING: OpenCASCADE was built WITHOUT optimisation." >&2
    echo "  Booleans and fillets will run several times slower than they should." >&2
    echo "  Cause: CXXFLAGS set in your environment overrides .cargo/config.toml." >&2
    echo "  Fix:   unset CXXFLAGS CFLAGS && rm -rf $target/*/build/occt-sys && $0" >&2
    echo "  Flags: $(grep '^CXX_FLAGS =' "$flags")" >&2
  fi
fi
