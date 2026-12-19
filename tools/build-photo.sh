#!/usr/bin/env bash
# Build the photo renderer and put it, with the OSPRay libraries it loads,
# where the host will look for it: parcad-photo beside the host binaries and
# their ospray/ folder beside it (crates/parcad-photo).
#
#     tools/build-photo.sh             # beside target/release, target/iterate and target/debug
#     tools/build-photo.sh --into DIR  # into DIR, as the Linux archive and the server image carry it
#
# OSPRay and everything it loads are built here from source, by OSPRay's own
# superbuild, pinned by version and checksum below. Intel's prebuilt releases
# are not used: they come under a binary licence that forbids linking into a
# reciprocal licence such as ours and making them available to third parties.
# The sources — OSPRay, Embree, Open Image Denoise, Open VKL, rkcommon, oneTBB —
# are all Apache-2.0. Open VKL is built though nothing here draws a volume:
# without it OSPRay 3.2 finds no ISPC target but AVX2, which fails on ARM. Cold, the superbuild is about 5 minutes on an M4 Pro; it is kept in
# target/ospray, and PARCAD_OSPRAY_DIR points at an install made elsewhere.
set -euo pipefail
cd "$(dirname "$0")/.."

version=3.2.0
source_sha=2c8108df2950bc5d1bc2a62f74629233dbe4f36e3f6a8ea032907d4a3fdc6750
# The x86 ISAs a server can have; AVX-512 is left out, which no host here has
# and which roughly doubles the Embree and OSPRay build.
case "$(uname -m)" in
  x86_64) isas="-DBUILD_ISA_SSE4=ON -DBUILD_ISA_AVX=ON -DBUILD_ISA_AVX2=ON -DBUILD_ISA_AVX512=OFF" ;;
  *) isas="" ;;
esac
options="-DCMAKE_BUILD_TYPE=Release -DINSTALL_IN_SEPARATE_DIRECTORIES=OFF \
  -DBUILD_TBB_FROM_SOURCE=ON -DBUILD_EMBREE_FROM_SOURCE=ON -DBUILD_OIDN_FROM_SOURCE=ON \
  -DBUILD_OPENVKL=ON -DBUILD_OPENVKL_FROM_SOURCE=ON -DBUILD_GLFW=OFF -DBUILD_OSPRAY_APPS=OFF -DBUILD_GPU_SUPPORT=OFF $isas"

into=""
case "${1:-}" in
  --into) into="${2:?--into needs a directory}" ;;
  "") ;;
  *) echo "usage: tools/build-photo.sh [--into DIR]" >&2; exit 2 ;;
esac

if [ -z "${PARCAD_OSPRAY_DIR:-}" ]; then
  # Open Image Denoise's build turns its weights into C++ with Python.
  for tool in cmake ninja python3 curl $([ "$(uname -s)" = Linux ] && echo patchelf); do
    command -v "$tool" >/dev/null ||
      { echo "building OSPRay needs $tool: install it (apt install cmake ninja-build python3 curl patchelf; brew install cmake ninja)" >&2; exit 1; }
  done
  stamp=$(printf '%s %s %s' "$version" "$source_sha" "$options" | shasum -a 256 | cut -c1-12)
  root="$PWD/target/ospray"
  install="$root/install-$version-$(uname -s)-$(uname -m)-$stamp"
  if [ ! -f "$install/.built" ]; then
    mkdir -p "$root"
    tarball="$root/ospray-$version.tar.gz"
    [ -f "$tarball" ] || curl -fsSL -o "$tarball" "https://github.com/RenderKit/ospray/archive/refs/tags/v$version.tar.gz"
    echo "$source_sha  $tarball" | shasum -a 256 -c - >/dev/null ||
      { echo "$tarball does not match the pinned checksum; deleted" >&2; rm -f "$tarball"; exit 1; }
    rm -rf "$root/ospray-$version" "$root/build-$stamp"
    tar -xzf "$tarball" -C "$root"
    mkdir -p "$root/build-$stamp"
    # Embree's curve kernels take gigabytes each to compile: a container with 14 jobs and 8 GB
    # was killed. PARCAD_OSPRAY_JOBS caps them.
    jobs=${PARCAD_OSPRAY_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)}
    # Open VKL 2.0.1 asks for a CMake older than 3.5, which CMake 4 refuses.
    export CMAKE_POLICY_VERSION_MINIMUM=3.5
    # shellcheck disable=SC2086
    cmake -S "$root/ospray-$version/scripts/superbuild" -B "$root/build-$stamp" -G Ninja \
      -DCMAKE_INSTALL_PREFIX="$install" -DBUILD_JOBS="$jobs" $options > "$root/build-$stamp/configure.log"
    echo "ospray:           building from source into $install (log: $root/build-$stamp/build.log)"
    cmake --build "$root/build-$stamp" > "$root/build-$stamp/build.log" 2>&1 ||
      { tail -40 "$root/build-$stamp/build.log" >&2; exit 1; }
    # Each project's own licence, from the sources the superbuild fetched.
    mkdir -p "$install/licenses"
    cp "$root/ospray-$version/LICENSE.txt" "$install/licenses/ospray-LICENSE.txt"
    for dep in embree oidn openvkl rkcommon tbb; do
      cp "$root/build-$stamp/$dep/src/LICENSE.txt" "$install/licenses/$dep-LICENSE.txt"
    done
    cp "$root/build-$stamp/oidn/src/weights/LICENSE.txt" "$install/licenses/oidn-weights-LICENSE.txt"
    touch "$install/.built"
  fi
  PARCAD_OSPRAY_DIR="$install"
fi
export PARCAD_OSPRAY_DIR
echo "ospray:           $PARCAD_OSPRAY_DIR"

cargo build --locked --release -p parcad-photo --features renderer --bins
built=target/release/parcad-photo

# What the renderer loads, and nothing for GPUs, MPI or OSPRay's viewer.
libraries() {
  find "$PARCAD_OSPRAY_DIR/lib" -maxdepth 1 \( -type f -o -type l \) | grep -E \
    '/lib(ospray|ospray_module_cpu|ospray_module_denoiser|embree4|OpenImageDenoise|OpenImageDenoise_core|OpenImageDenoise_device_cpu|openvkl|openvkl_module_cpu_device(_[0-9]+)?|rkcommon|tbb|tbbmalloc)\.(so|[0-9]|dylib)'
}

install_into() {
  local dir="$1"
  mkdir -p "$dir/ospray"
  [ "$(cd "$dir" && pwd)/parcad-photo" -ef "$built" ] || cp -f "$built" "$dir/parcad-photo"
  libraries | while read -r lib; do cp -fP "$lib" "$dir/ospray/"; done
  # Linux looks a library's own dependencies up by its RUNPATH alone, never the binary's: OSPRay's
  # denoiser found Open Image Denoise and not the core library beside it until each lib said $ORIGIN.
  if [ "$(uname -s)" = Linux ]; then
    find "$dir/ospray" -maxdepth 1 -type f -name 'lib*.so*' -exec patchelf --set-rpath '$ORIGIN' {} \;
  fi
  [ -d "$PARCAD_OSPRAY_DIR/licenses" ] && { mkdir -p "$dir/licenses/ospray"; cp -f "$PARCAD_OSPRAY_DIR"/licenses/* "$dir/licenses/ospray/"; }
  echo "installed:        $dir/parcad-photo"
}

if [ -n "$into" ]; then
  install_into "$into"
else
  for profile in release iterate debug; do
    [ -d "target/$profile" ] && install_into "target/$profile"
  done
fi
