// Links the renderer against OSPRay's prebuilt release. The host half builds
// without it, so this does nothing unless the `renderer` feature is on.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=PARCAD_OSPRAY_DIR");
    if std::env::var_os("CARGO_FEATURE_RENDERER").is_none() {
        return;
    }
    let Some(dir) = std::env::var_os("PARCAD_OSPRAY_DIR").map(PathBuf::from) else {
        panic!(
            "the photo renderer links OSPRay: run tools/build-photo.sh, which fetches \
             the pinned release, or point PARCAD_OSPRAY_DIR at an unpacked OSPRay 3.2"
        );
    };
    let lib = dir.join("lib");
    if !lib.is_dir() {
        panic!("PARCAD_OSPRAY_DIR={} has no lib/: it should be an unpacked OSPRay release", dir.display());
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=dylib=ospray");
    // Installed, the libraries sit in ospray/ beside the binary; in a build tree,
    // in the release itself.
    let beside = if cfg!(target_os = "macos") { "@executable_path/ospray" } else { "$ORIGIN/ospray" };
    println!("cargo:rustc-link-arg=-Wl,-rpath,{beside}");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
}
