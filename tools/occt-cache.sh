#!/usr/bin/env bash
# Content-addressed local cache for the compiled OpenCASCADE static libraries.
#
# OpenCASCADE takes ~5 min and ~2.3 GB (mostly CMake `.o` files) to compile from
# source, yet the installed `lib/` + `include/` is only ~200 MB. Without a shared
# cache, every git worktree and profile pays that cost again for identical inputs.
#
# Usage (sourced by tools/build-worker.sh, tools/check.sh, tools/bench-kernel.sh):
#   source tools/occt-cache.sh
#   occt_cache_resolve && echo "hit: $PARCAD_OCCT_PREBUILT"
#
# Or run directly to inspect or clean the cache:
#   tools/occt-cache.sh            # print cache path and hit/miss status
#   tools/occt-cache.sh --key      # print the content hash only
#
# Environment overrides:
#   PARCAD_OCCT_PREBUILT    Honoured as-is when already set (e.g. CI).
#   PARCAD_OCCT_CACHE_DIR   Cache root (default: ${XDG_CACHE_HOME:-$HOME/.cache}/parcad/occt).
#   PARCAD_OCCT_KEEP_BUILD  Set to 1 to keep target/*/build/occt-sys-*/out/build
#                           after caching (useful when iterating on OCCT patches).

_occt_sha256() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$@"
  else
    sha256sum "$@"
  fi
}

_occt_repo_root() {
  if [ -n "${_OCCT_CACHE_ROOT:-}" ]; then
    printf '%s\n' "$_OCCT_CACHE_ROOT"
  else
    git rev-parse --show-toplevel 2>/dev/null || pwd
  fi
}

occt_cache_root_dir() {
  printf '%s\n' "${PARCAD_OCCT_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/parcad/occt}"
}

occt_cache_key() {
  local repo triple hash
  repo=$(_occt_repo_root)
  triple=$(rustc -vV | awk '/^host: /{print $2}')
  # Hash relative paths from repo root so every git worktree computes the same key.
  hash=$(
    (
      cd "$repo"
      printf 'opt=%s\n' "${PARCAD_OCCT_OPT:--O2}"
      _occt_sha256 \
        vendor/occt-sys/OCCT/adm/cmake/version.cmake \
        cmake/occt-toolchain.cmake \
        vendor/occt-sys/build.rs
      if [ -d vendor/occt-sys/patches ]; then
        LC_ALL=C find vendor/occt-sys/patches -maxdepth 1 -type f -name '*.patch' \
          | sort \
          | while IFS= read -r p; do _occt_sha256 "$p"; done
      fi
    ) | _occt_sha256 | awk '{print substr($1, 1, 16)}'
  )
  printf '%s-%s\n' "$triple" "$hash"
}

occt_cache_dir() {
  printf '%s/%s\n' "$(occt_cache_root_dir)" "$(occt_cache_key)"
}

_occt_cache_valid() {
  local dir="$1"
  [ -f "$dir/.ready" ] && [ -d "$dir/include" ] || return 1
  ls "$dir"/lib*/*TKernel* >/dev/null 2>&1
}

# Export PARCAD_OCCT_PREBUILT if already set or present in the local cache.
# Returns 0 on hit, 1 on miss.
occt_cache_resolve() {
  if [ -n "${PARCAD_OCCT_PREBUILT:-}" ]; then
    return 0
  fi
  local dir
  dir=$(occt_cache_dir)
  if _occt_cache_valid "$dir"; then
    export PARCAD_OCCT_PREBUILT="$dir"
    return 0
  fi
  return 1
}

# Save a finished `target/<profile>/build/occt-sys-*/out` into the local cache,
# keeping `lib*`, `include`, and `TKBO*/flags.make` (which build-worker.sh reads
# to verify -O2 took effect). Prunes older cache entries beyond the 2 newest.
occt_cache_save() {
  local out="$1"
  [ -d "$out/include" ] && ls "$out"/lib*/*TKernel* >/dev/null 2>&1 || return 1

  local root dir tmp
  root=$(occt_cache_root_dir)
  dir=$(occt_cache_dir)
  mkdir -p "$root"

  if ! _occt_cache_valid "$dir"; then
    tmp="$root/.staging-$$-$(date +%s)"
    rm -rf "$tmp"
    mkdir -p "$tmp"
    cp -R "$out"/lib* "$out/include" "$tmp/"
    if [ -d "$out/build" ]; then
      (cd "$out" && find build -name flags.make -path '*TKBO*') | while IFS= read -r f; do
        mkdir -p "$tmp/$(dirname "$f")"
        cp "$out/$f" "$tmp/$f"
      done
    fi
    touch "$tmp/.ready"
    if mv "$tmp" "$dir" 2>/dev/null; then
      :
    else
      # Another process populated the same key concurrently.
      rm -rf "$tmp"
    fi
  fi

  # Keep at most the 2 newest cached OCCT installs so upgrades do not accumulate.
  local count=0 entry
  while IFS= read -r entry; do
    [ -n "$entry" ] || continue
    count=$((count + 1))
    if [ "$count" -gt 2 ] && [ "$entry" != "$dir" ]; then
      rm -rf "$entry"
    fi
  done < <(
    python3 - "$root" <<'PY'
import os, sys
root = sys.argv[1]
if not os.path.isdir(root):
    sys.exit(0)
dirs = []
for name in os.listdir(root):
    if name.startswith("."):
        continue
    p = os.path.join(root, name)
    if os.path.isdir(p) and os.path.isfile(os.path.join(p, ".ready")):
        dirs.append((os.path.getmtime(p), p))
for _, p in sorted(dirs, reverse=True):
    print(p)
PY
  )

  # Drop the ~2 GB intermediate CMake object tree once the install is safely cached.
  if [ "${PARCAD_OCCT_KEEP_BUILD:-0}" != "1" ] && _occt_cache_valid "$dir"; then
    rm -rf "$out/build" "$out/occt-src" "$out/occt-patched"
  fi

  export PARCAD_OCCT_PREBUILT="$dir"
}

# Build OCCT once into the release profile if not cached, then save & export.
occt_cache_ensure() {
  if occt_cache_resolve; then
    return 0
  fi
  local out
  out=$(cargo build --locked --release -p opencascade-sys --message-format=json \
    | jq -r 'select(.reason == "build-script-executed" and (.package_id | test("occt-sys"))) | .out_dir' \
    | tail -1)
  [ -d "$out/include" ] || {
    echo "no OpenCASCADE install at '${out:-the release profile}'" >&2
    return 1
  }
  occt_cache_save "$out"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -euo pipefail
  _OCCT_CACHE_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
  case "${1:-}" in
    --key) occt_cache_key ;;
    "")
      dir=$(occt_cache_dir)
      if _occt_cache_valid "$dir"; then
        echo "hit:  $dir ($(du -sh "$dir" | awk '{print $1}'))"
      else
        echo "miss: $dir"
      fi
      ;;
    *) echo "usage: tools/occt-cache.sh [--key]" >&2; exit 2 ;;
  esac
fi
