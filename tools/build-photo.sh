#!/usr/bin/env bash
# Build the photo renderers and put them, with the libraries they load, where
# the host will look for them: parcad-photo-gpu and parcad-photo beside the host
# binaries and their ospray/ folder beside them (crates/parcad-photo).
#
#     tools/build-photo.sh              # beside target/release, target/iterate and target/debug
#     tools/build-photo.sh --into DIR   # into DIR, as a release archive carries them
#     tools/build-photo.sh --bundle     # where `tauri build --config src-tauri/tauri.photo.conf.json` takes them
#     tools/build-photo.sh --server ... # for a machine without a graphics card: parcad-photo alone
#
# parcad-photo-gpu is ours, over the system's own graphics API, and needs only
# Open Image Denoise. parcad-photo is OSPRay, on the processor. Windows has the
# first alone, which there also runs on the processor (docs/ARCHITECTURE.md, "A
# photo for a person").
#
# Every library is built here from source, pinned by version and checksum: oneTBB,
# Embree and OSPRay by OSPRay's own superbuild, which holds the pins of what it
# fetches, and Open Image Denoise after it, without the 49 MB of networks it
# carries for pictures ours never are. Intel's prebuilt releases are not used:
# they come under a binary licence that forbids linking into a reciprocal
# licence such as ours and making them available to third parties. The sources
# are all Apache-2.0. Open VKL is built though nothing here draws a volume:
# without it OSPRay 3.2 finds no ISPC target but AVX2, which fails on ARM.
# Cold, this is about 5 minutes on an M4 Pro; it is kept in target/ospray, and
# PARCAD_OSPRAY_DIR points at an install made elsewhere.
set -euo pipefail
cd "$(dirname "$0")/.."

version=3.2.0
source_sha=2c8108df2950bc5d1bc2a62f74629233dbe4f36e3f6a8ea032907d4a3fdc6750
oidn_version=2.3.0
oidn_sha=cce3010962ec84e0ba1acd8c9055a3d8de402fedb1b463517cfeb920a276e427
# The networks for a picture with its albedo and normals: a still one's, and a turning part's (denoise.rs).
networks="rt_hdr_alb_nrm rt_hdr_alb_nrm_small"

case "$(uname -s)" in
  Darwin) os=mac ;;
  Linux) os=linux ;;
  MINGW*|MSYS*|CYGWIN*) os=windows ;;
  *) echo "no photo renderer for $(uname -s)" >&2; exit 1 ;;
esac
exe=""
[ $os = windows ] && exe=.exe

into=""
bundle=""
server=""
while [ $# -gt 0 ]; do
  case "$1" in
    --into) into="${2:?--into needs a directory}"; shift 2 ;;
    --bundle) bundle=yes; shift ;;
    --server) server=yes; shift ;;
    *) echo "usage: tools/build-photo.sh [--server] [--into DIR | --bundle]" >&2; exit 2 ;;
  esac
done

# The x86 ISAs a server can have; AVX-512 is left out, which no host here has
# and which roughly doubles the Embree and OSPRay build.
case "$(uname -m)" in
  x86_64) isas="-DBUILD_ISA_SSE4=ON -DBUILD_ISA_AVX=ON -DBUILD_ISA_AVX2=ON -DBUILD_ISA_AVX512=OFF" ;;
  *) isas="" ;;
esac
options="-DCMAKE_BUILD_TYPE=Release -DINSTALL_IN_SEPARATE_DIRECTORIES=OFF \
  -DBUILD_TBB_FROM_SOURCE=ON -DBUILD_EMBREE_FROM_SOURCE=ON -DBUILD_OIDN=OFF \
  -DBUILD_OPENVKL=ON -DBUILD_OPENVKL_FROM_SOURCE=ON -DBUILD_GLFW=OFF -DBUILD_OSPRAY_APPS=OFF -DBUILD_GPU_SUPPORT=OFF $isas"
oidn_options="-DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_LIBDIR=lib -DOIDN_APPS=OFF -DOIDN_ZIP_MODE=ON \
  -DOIDN_FILTER_RT=OFF -DOIDN_FILTER_RTLIGHTMAP=OFF"
if [ $os = mac ]; then
  # Metal 3, which the denoiser's kernels are written in.
  options="$options -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0"
  oidn_options="$oidn_options -DOIDN_DEVICE_METAL=ON -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0"
fi

sha256() { if command -v shasum >/dev/null; then shasum -a 256 "$@"; else sha256sum "$@"; fi; }

# fetch URL FILE SHA: FILE appears only once it has the pinned contents.
fetch() {
  [ -f "$2" ] && return
  curl -fsSL --retry 3 -o "$2.part" "$1"
  echo "$3  $2.part" | sha256 -c - >/dev/null ||
    { echo "$2.part, from $1, does not match the pinned checksum" >&2; exit 1; }
  mv "$2.part" "$2"
}

# logged LOG COMMAND...: quiet, unless it fails.
logged() {
  local log="$1"
  shift
  "$@" > "$log" 2>&1 || { tail -40 "$log" >&2; exit 1; }
}

# A path as CMake reads it: Windows' own, under a Unix shell there.
native() { if [ $os = windows ]; then cygpath -m "$1"; else echo "$1"; fi; }

if [ -z "${PARCAD_OSPRAY_DIR:-}" ]; then
  needed="cmake curl"
  [ $os = windows ] || needed="$needed ninja"
  [ $os = linux ] && needed="$needed patchelf"
  for tool in $needed; do
    command -v "$tool" >/dev/null ||
      { echo "building the photo renderer's libraries needs $tool: install it (apt install cmake ninja-build curl patchelf; brew install cmake ninja)" >&2; exit 1; }
  done
  stamp=$(printf '%s %s %s %s %s' "$version" "$source_sha" "$options" "$oidn_sha" "$oidn_options" | sha256 | cut -c1-12)
  root="$PWD/target/ospray"
  install="$root/install-$version-$os-$(uname -m)-$stamp"
  if [ ! -f "$install/.built" ]; then
    mkdir -p "$root"
    ospray_tar="$root/ospray-$version.tar.gz"
    oidn_tar="$root/oidn-$oidn_version.src.tar.gz"
    fetch "https://github.com/RenderKit/ospray/archive/refs/tags/v$version.tar.gz" "$ospray_tar" $source_sha
    fetch "https://github.com/OpenImageDenoise/oidn/releases/download/v$oidn_version/oidn-$oidn_version.src.tar.gz" "$oidn_tar" $oidn_sha
    # Sources and build together in one folder, fresh each time and gone once installed.
    work="$root/work-$stamp"
    rm -rf "${root:?}/work-${stamp:?}" "${install:?}"
    mkdir -p "$work/build" "$work/oidn" "$install"
    tar -xzf "$ospray_tar" -C "$work"
    tar -xzf "$oidn_tar" -C "$work"
    ospray_src="$work/ospray-$version"
    oidn_src="$work/oidn-$oidn_version"
    # Embree's curve kernels take gigabytes each to compile: a container with 14 jobs and 8 GB
    # was killed. PARCAD_OSPRAY_JOBS caps them.
    jobs=${PARCAD_OSPRAY_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)}
    # Open VKL 2.0.1 asks for a CMake older than 3.5, which CMake 4 refuses.
    export CMAKE_POLICY_VERSION_MINIMUM=3.5
    # CMake finds Visual Studio's compiler by itself; Ninja would need its shell. Without OSPRay,
    # Windows needs only what the denoiser is built from.
    generator="-G Ninja"
    targets=""
    if [ $os = windows ]; then
      generator=""
      targets="--target tbb ispc"
    fi
    echo "libraries:        building from source into $install (logs: $work/*.log)"
    # shellcheck disable=SC2086
    logged "$work/configure.log" cmake -S "$(native "$ospray_src/scripts/superbuild")" -B "$(native "$work/build")" $generator \
      -DCMAKE_INSTALL_PREFIX="$(native "$install")" -DBUILD_JOBS="$jobs" $options
    # shellcheck disable=SC2086
    logged "$work/build.log" cmake --build "$(native "$work/build")" --config Release $targets
    ispc=$(find "$work/build" "$install" -type f -name "ispc$exe" | head -1)
    test -n "$ispc" || { echo "the superbuild left no ispc under $work/build" >&2; exit 1; }
    # shellcheck disable=SC2086
    logged "$work/oidn-configure.log" cmake -S "$(native "$oidn_src")" -B "$(native "$work/oidn")" $generator \
      -DCMAKE_INSTALL_PREFIX="$(native "$install")" -DISPC_EXECUTABLE="$(native "$ispc")" -DTBB_ROOT="$(native "$install")" $oidn_options
    logged "$work/oidn-build.log" cmake --build "$(native "$work/oidn")" --config Release --parallel "$jobs" --target install
    for network in $networks; do cp "$oidn_src/weights/$network.tza" "$install/"; done
    # Each project's own licence, from the sources it was built from.
    mkdir -p "$install/licenses"
    cp "$oidn_src/LICENSE.txt" "$install/licenses/oidn-LICENSE.txt"
    cp "$oidn_src/weights/LICENSE.txt" "$install/licenses/oidn-weights-LICENSE.txt"
    cp "$oidn_src"/third-party-programs*.txt "$install/licenses/"
    cp "$work/build/tbb/src/LICENSE.txt" "$install/licenses/tbb-LICENSE.txt"
    if [ $os != windows ]; then
      cp "$ospray_src/LICENSE.txt" "$install/licenses/ospray-LICENSE.txt"
      for dep in embree openvkl rkcommon; do
        cp "$work/build/$dep/src/LICENSE.txt" "$install/licenses/$dep-LICENSE.txt"
      done
    fi
    touch "$install/.built"
    rm -rf "${root:?}/work-${stamp:?}"
  fi
  PARCAD_OSPRAY_DIR="$install"
fi
export PARCAD_OSPRAY_DIR
echo "libraries:        $PARCAD_OSPRAY_DIR"

case "$os-$server" in
  windows-*) programs="parcad-photo-gpu" ;;
  *-yes) programs="parcad-photo" ;;
  *) programs="parcad-photo parcad-photo-gpu" ;;
esac
# One at a time: built together, the one for the graphics card links OSPRay too.
for program in $programs; do
  feature=renderer
  [ "$program" = parcad-photo ] || feature=gpu-renderer
  cargo build --locked --release -p parcad-photo --features $feature --bin "$program"
done

# What the renderers load, and nothing for MPI or OSPRay's viewer.
libraries() {
  if [ $os = windows ]; then
    find "$PARCAD_OSPRAY_DIR/bin" -maxdepth 1 -type f | grep -E '/(OpenImageDenoise|OpenImageDenoise_core|OpenImageDenoise_device_cpu|tbb12)\.dll$'
  else
    find "$PARCAD_OSPRAY_DIR/lib" -maxdepth 1 -type f | grep -E \
      '/lib(ospray|ospray_module_cpu|embree4|OpenImageDenoise|OpenImageDenoise_core|OpenImageDenoise_device_(cpu|metal)|openvkl|openvkl_module_cpu_device(_[0-9]+)?|rkcommon|tbb|tbbmalloc)\.(so|[0-9]|dylib)'
  fi
}

# What the libraries link each other by.
linked_names() {
  libraries | while read -r lib; do
    case $os in
      mac) otool -L "$lib" | sed -n 's|^.*@rpath/\([^ ]*\) .*|\1|p' | tail -n +2 ;;
      linux) patchelf --print-needed "$lib" ;;
    esac
  done
}

# The one name a library is looked for by: the short one it is linked by, or its full version for a
# module opened by path. The others are links to it, and a bundle copies what a link points at.
loaded_as() {
  local full short
  full=$(basename "$1")
  case $os in
    windows) echo "$full"; return ;;
    mac) short=$(basename "$(otool -D "$1" | tail -1)") ;;
    linux) short=$(patchelf --print-soname "$1") ;;
  esac
  case "$full" in
    *_module_* | *_device_*) if grep -qxF "$short" <<<"$linked"; then echo "$short"; else echo "$full"; fi ;;
    *) echo "$short" ;;
  esac
}

install_into() {
  local dir="${1:?}"
  # An older build's libraries would be loaded beside this one's.
  rm -rf "${dir:?}/ospray"
  mkdir -p "$dir/ospray"
  for program in $programs; do
    [ "$dir/$program$exe" -ef "target/release/$program$exe" ] || cp -f "target/release/$program$exe" "$dir/"
  done
  local linked
  linked=$(linked_names)
  libraries | while read -r lib; do install -m 755 "$lib" "$dir/ospray/$(loaded_as "$lib")"; done
  # Names of what is inside are a sixth of the size. A Mac refuses a library whose signature a
  # change broke, so it is signed anew.
  case $os in
    mac)
      strip -x "$dir"/ospray/*.dylib 2>/dev/null
      codesign --force --sign - "$dir"/ospray/*.dylib 2>/dev/null
      ;;
    linux) strip --strip-unneeded "$dir"/ospray/*.so* ;;
  esac
  for network in $networks; do cp -f "$PARCAD_OSPRAY_DIR/$network.tza" "$dir/ospray/"; done
  # Linux looks a library's own dependencies up by its RUNPATH alone, never the binary's: Open
  # Image Denoise did not find the core library beside it until each lib said $ORIGIN.
  if [ $os = linux ]; then
    find "$dir/ospray" -maxdepth 1 -type f -name 'lib*.so*' -exec patchelf --set-rpath '$ORIGIN' {} \;
  fi
  if [ -d "$PARCAD_OSPRAY_DIR/licenses" ]; then
    mkdir -p "$dir/licenses/ospray"
    cp -f "$PARCAD_OSPRAY_DIR"/licenses/* "$dir/licenses/ospray/"
  fi
  echo "installed:        $programs in $dir, with $(du -sh "$dir/ospray" | cut -f1 | tr -d ' ') of libraries in ospray/"
}

if [ -n "$bundle" ]; then
  # An `externalBin` file carries its target triple, as in tools/build-worker.sh. Both are gitignored.
  triple=$(rustc -vV | awk '/^host: /{print $2}')
  mkdir -p app/src-tauri/binaries app/src-tauri/photo
  install_into app/src-tauri/photo
  for program in $programs; do
    mv -f "app/src-tauri/photo/$program$exe" "app/src-tauri/binaries/$program-$triple$exe"
  done
elif [ -n "$into" ]; then
  mkdir -p "$into"
  install_into "$into"
else
  for profile in release iterate debug; do
    if [ -d "target/$profile" ]; then install_into "target/$profile"; fi
  done
fi
