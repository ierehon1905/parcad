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
#   PARCAD_OCCT_KEEP_BUILD  Set to 1 to keep target/*/build/occt-sys/*/out/build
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

# The OpenCASCADE sources as they stand: the committed tree, then what differs
# from it. Without this an edit under OCCT/ would link the old libraries.
_occt_sources() {
  git rev-parse HEAD:vendor/occt-sys/OCCT || return 1
  git diff HEAD -- vendor/occt-sys/OCCT
  # Ignored files too: OCCT's own .gitignore ignores anything new under src/.
  git ls-files --others -z --exclude .DS_Store -- vendor/occt-sys/OCCT \
    | while IFS= read -r -d '' f; do _occt_sha256 "$f"; done
}

# Relative paths from the repo root, so every git worktree computes the same key.
# Fails outside a git checkout, where nothing says cheaply what the sources are.
occt_cache_key() {
  local repo triple sources hash
  repo=$(_occt_repo_root)
  triple=$(rustc -vV | awk '/^host: /{print $2}')
  sources=$(cd "$repo" && _occt_sources 2>/dev/null | _occt_sha256; exit "${PIPESTATUS[0]}") || return 1
  hash=$(
    (
      cd "$repo"
      printf 'opt=%s\nsources=%s\n' "$(_occt_opt)" "$sources"
      _occt_sha256 cmake/occt-toolchain.cmake vendor/occt-sys/build.rs
      LC_ALL=C find vendor/occt-sys/patches -maxdepth 1 -type f -name '*.patch' \
        | sort \
        | while IFS= read -r p; do _occt_sha256 "$p"; done
    ) | _occt_sha256 | awk '{print substr($1, 1, 16)}'
  )
  printf '%s-%s\n' "$triple" "$hash"
}

occt_cache_dir() {
  local key
  key=$(occt_cache_key) || return 1
  printf '%s/%s\n' "$(occt_cache_root_dir)" "$key"
}

_occt_opt() { printf '%s\n' "${PARCAD_OCCT_OPT:--O2}"; }

# Whether an install was compiled at the level asked for. A Visual Studio build
# writes no flags.make and passes unread, as in tools/build-worker.sh.
_occt_built_at_opt() {
  local flags
  flags=$(find "$1/build" -name flags.make -path '*TKBO*' 2>/dev/null | head -1)
  if [ -z "$flags" ]; then
    [ -n "$(find "$1/build" -maxdepth 2 -name '*.sln' 2>/dev/null | head -1)" ]
    return
  fi
  grep '^CXX_FLAGS =' "$flags" | grep -oE -- '-O[0-9sz]' | tail -1 | grep -qx -- "$(_occt_opt)"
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
  dir=$(occt_cache_dir) || return 1
  if _occt_cache_valid "$dir"; then
    touch "$dir/.ready"   # last used, which is what eviction goes by
    export PARCAD_OCCT_PREBUILT="$dir"
    return 0
  fi
  return 1
}

# Save a finished `target/<profile>/build/occt-sys/*/out` into the local cache,
# keeping `lib*`, `include`, and `TKBO*/flags.make` (which build-worker.sh reads
# to verify -O2 took effect). An entry nobody has used for 14 days goes when a
# newer one arrives; one in use by another worktree is never that old.
occt_cache_save() {
  local out="$1"
  [ -d "$out/include" ] && ls "$out"/lib*/*TKernel* >/dev/null 2>&1 || return 1

  local root dir tmp
  root=$(occt_cache_root_dir)
  dir=$(occt_cache_dir) || return 1
  mkdir -p "$root"

  if ! _occt_cache_valid "$dir"; then
    tmp="$root/.staging-$$-$(date +%s)"
    rm -rf "$tmp"
    mkdir -p "$tmp"
    # A copy cut short, as on a full disk, must not be marked ready.
    if ! cp -R "$out"/lib* "$out/include" "$tmp/"; then
      echo "occt-cache: could not copy $out; not cached" >&2
      rm -rf "$tmp"
      return 1
    fi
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

  local ready
  while IFS= read -r ready; do
    [ "${ready%/.ready}" = "$dir" ] || rm -rf "${ready%/.ready}"
  done < <(find "$root" -mindepth 2 -maxdepth 2 -name .ready -mtime +14)

  # Drop the ~2 GB intermediate CMake object tree once the install is safely cached.
  if [ "${PARCAD_OCCT_KEEP_BUILD:-0}" != "1" ] && _occt_cache_valid "$dir"; then
    rm -rf "$out/build" "$out/occt-src" "$out/occt-patched"
    # The flags stay: cargo may hand this same directory back on a later miss.
    [ -d "$dir/build" ] && cp -R "$dir/build" "$out/build"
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
  if ! _occt_built_at_opt "$out"; then
    echo "OpenCASCADE at $out was not compiled at $(_occt_opt), so it is not cached." >&2
    echo "  Fix: unset CXXFLAGS CFLAGS, delete $(dirname "$out"), and run this again." >&2
    return 1
  fi
  # Outside a git checkout there is no key: use the install where it stands.
  occt_cache_save "$out" || export PARCAD_OCCT_PREBUILT="$out"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -euo pipefail
  _OCCT_CACHE_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
  case "${1:-}" in
    --key) occt_cache_key ;;
    "")
      dir=$(occt_cache_dir) || { echo "no cache: not a git checkout" >&2; exit 1; }
      if _occt_cache_valid "$dir"; then
        echo "hit:  $dir ($(du -sh "$dir" | awk '{print $1}'))"
      else
        echo "miss: $dir"
      fi
      ;;
    *) echo "usage: tools/occt-cache.sh [--key]" >&2; exit 2 ;;
  esac
fi
