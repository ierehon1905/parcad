// Tells the renderers where their libraries are, and links the one that is OSPRay.
// The host half builds without either.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=PARCAD_OSPRAY_DIR");
    let on = |feature: &str| std::env::var_os(format!("CARGO_FEATURE_{feature}")).is_some();
    if !on("RENDERER") && !on("GPU_RENDERER") {
        return;
    }
    // Beside the binary in an archive, else where a bundle keeps its resources (FOLDERS in src/denoise.rs).
    let installed: &[&str] = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => &["@executable_path/ospray", "@executable_path/../Resources/ospray"],
        Ok("windows") => &[],
        _ => &["$ORIGIN/ospray", "$ORIGIN/../lib/ParCAD/ospray"],
    };
    for folder in installed {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{folder}");
    }
    if !on("RENDERER") {
        return;
    }
    let Some(dir) = std::env::var_os("PARCAD_OSPRAY_DIR").map(PathBuf::from) else {
        panic!(
            "the photo renderer links OSPRay: run tools/build-photo.sh, which builds it, \
             or point PARCAD_OSPRAY_DIR at an install of OSPRay 3.2"
        );
    };
    let lib = dir.join("lib");
    if !lib.is_dir() {
        panic!("PARCAD_OSPRAY_DIR={} has no lib/: it should be an install of OSPRay", dir.display());
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=dylib=ospray");
    // Never for the binaries: one that finds its libraries in the build tree hides that a bundle lacks them.
    println!("cargo:rustc-link-arg-examples=-Wl,-rpath,{}", lib.display());
}
