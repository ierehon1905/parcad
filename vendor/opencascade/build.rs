fn main() {
    cxx_build::bridges(["src/history.rs", "src/sweep.rs", "src/curve.rs", "src/skin.rs", "src/surfacing.rs", "src/inspect.rs", "src/memory.rs", "src/step.rs"])
        .cpp(true)
        // OCCT 8.0 requires C++17; see vendor/opencascade-sys/build.rs.
        .std("c++17")
        // <windows.h> makes both words nothing: named so everywhere, a field called `near` fails on a Mac too.
        .define("near", "")
        .define("far", "")
        .include(occt_sys::occt_include_path())
        .include(".")
        .compile("parcad_opencascade_history");

    println!("cargo:rerun-if-changed=src/history.rs");
    println!("cargo:rerun-if-changed=include/history.hxx");
    println!("cargo:rerun-if-changed=include/local_boolean.hxx");
    println!("cargo:rerun-if-changed=include/unify.hxx");
    println!("cargo:rerun-if-changed=src/sweep.rs");
    println!("cargo:rerun-if-changed=include/sweep.hxx");
    println!("cargo:rerun-if-changed=src/curve.rs");
    println!("cargo:rerun-if-changed=include/curve.hxx");
    println!("cargo:rerun-if-changed=src/skin.rs");
    println!("cargo:rerun-if-changed=include/skin.hxx");
    println!("cargo:rerun-if-changed=src/surfacing.rs");
    println!("cargo:rerun-if-changed=include/surfacing.hxx");
    println!("cargo:rerun-if-changed=src/inspect.rs");
    println!("cargo:rerun-if-changed=include/inspect.hxx");
    println!("cargo:rerun-if-changed=src/memory.rs");
    println!("cargo:rerun-if-changed=include/memory.hxx");
    println!("cargo:rerun-if-changed=src/step.rs");
    println!("cargo:rerun-if-changed=include/step.hxx");
}
