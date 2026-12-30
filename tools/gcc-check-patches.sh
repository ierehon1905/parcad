#!/usr/bin/env bash
#
# Compile every OpenCASCADE file our patches change with GCC 11, which is what
# builds the hosted server and the Linux app. clang on a Mac takes code GCC
# refuses, and GitHub says so only after twenty-six minutes. Under a minute:
#
#     tools/gcc-check-patches.sh
#
# It checks the syntax and types only: no linking, no geometry. Needs Docker, and
# any kernel already built here, for the headers the patches leave alone.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
include=${PARCAD_OCCT_PREBUILT:-$(ls -td "$HOME"/.cache/parcad/occt/*/ 2>/dev/null | head -1)}/include
[ -d "$include" ] || { echo "no built kernel to take headers from: run tools/build-worker.sh first" >&2; exit 2; }
docker info >/dev/null 2>&1 || { echo "Docker is not running: start it and run this again" >&2; exit 2; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sed -n 's|^+++ b/\(src/[^[:space:]]*\).*|\1|p' vendor/occt-sys/patches/*.patch | sort -u >"$work/changed"
# The whole package of each changed file: its private headers are beside it.
while read -r file; do
  mkdir -p "$work/$(dirname "$file")"
  cp "vendor/occt-sys/OCCT/$(dirname "$file")"/* "$work/$(dirname "$file")/" 2>/dev/null || true
done <"$work/changed"
for patch in vendor/occt-sys/patches/*.patch; do
  (cd "$work" && patch -s -p1 --no-backup-if-mismatch <"$root/$patch")
done
grep '\.cxx$' "$work/changed" >"$work/files"

cat >"$work/inside.sh" <<'INSIDE'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
(apt-get update -qq && apt-get install -y -qq g++) >/dev/null 2>&1
g++ --version | head -1
includes=$(sed 's|/[^/]*$||' /work/changed | sort -u | sed 's|^|-I/work/|' | tr '\n' ' ')
export includes
one() {
  # shellcheck disable=SC2086
  g++ -std=c++17 -fsyntax-only -w -Wno-psabi $includes -I/headers "/work/$1" && echo "ok   $1" || { echo "FAIL $1"; return 1; }
}
export -f one
xargs -P 6 -I{} bash -c 'one {}' </work/files
INSIDE
docker run --rm -v "$work:/work:ro" -v "$include:/headers:ro" ubuntu:22.04 bash /work/inside.sh
