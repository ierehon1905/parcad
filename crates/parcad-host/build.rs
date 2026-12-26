use std::path::{Path, PathBuf};

fn main() {
    bundle_dsl();
    bundle_modules();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=PARCAD_JUDGED_WITH={:016x}", judged_with());
}

/// Every source this host reads a build and judges it with, for the key a
/// build is kept on disk by (`disk_cache/key.rs`). The kernel is not here: the
/// worker is another program, and that key digests its file.
const JUDGED_WITH: &[&str] = &[
    "src",
    "../parcad-evaluation/src",
    "../parcad-occt/src",
    "../parcad-core/src",
    "../../Cargo.lock",
];

/// FNV-1a over every file in `JUDGED_WITH`, by relative path and contents, in a fixed order.
fn judged_with() -> u64 {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let mut files = Vec::new();
    for source in JUDGED_WITH {
        println!("cargo:rerun-if-changed={source}");
        sources_under(&manifest.join(source), &mut files);
    }
    files.sort();
    let mut digest: u64 = 0xcbf2_9ce4_8422_2325;
    for file in files {
        let relative = file.strip_prefix(&manifest).expect("every source is under the manifest");
        let contents = std::fs::read(&file).unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        for byte in relative.to_string_lossy().bytes().chain([0]).chain(contents).chain([0]) {
            digest ^= u64::from(byte);
            digest = digest.wrapping_mul(0x0100_0000_01b3);
        }
    }
    digest
}

/// Dotfiles are left out: an editor's swap file or a `.DS_Store` is not source.
fn sources_under(path: &Path, files: &mut Vec<PathBuf>) {
    if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
        return;
    }
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap_or_else(|e| panic!("cannot list {}: {e}", path.display())) {
            sources_under(&entry.expect("a directory entry").path(), files);
        }
    } else if path.is_file() {
        files.push(path.to_path_buf());
    }
}

/// Compile `app/src/dsl.ts` into one plain-JS file for the script sandbox.
///
/// The sandbox runs agent-authored scripts against the *same* authoring layer
/// the editor and `tools/run.ts` use. Bundling it here rather than checking a
/// built copy into the tree is the same rule as the intent graphs: a generated
/// artifact that is committed does not fail when its source changes under it,
/// it just quietly describes an older DSL. This one would be worse than stale
/// documentation — an agent would be told an operation exists that the kernel
/// no longer has, or the reverse.
fn bundle_dsl() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let app_src = manifest.join("../../app/src");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    // The DSL's own imports are followed by the bundler; watch the entry files
    // and every module inside app/src/dsl/ so new submodules trigger rebuilds
    // and feed docs.rs + editor_types.rs without hardcoding a single monolith.
    let mut dsl_submodules: Vec<String> = Vec::new();
    let dsl_dir = app_src.join("dsl");
    println!("cargo:rerun-if-changed={}", dsl_dir.display());
    if dsl_dir.is_dir() {
        for entry in std::fs::read_dir(&dsl_dir).expect("reading app/src/dsl") {
            let path = entry.expect("reading app/src/dsl entry").path();
            if path.extension().and_then(|s| s.to_str()) == Some("ts") {
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                if !name.ends_with(".test.ts") {
                    dsl_submodules.push(format!("dsl/{name}"));
                }
            }
        }
        // Keep core primitives first in the generated reference, with any newly
        // added dsl/*.ts module included automatically in alphabetical order.
        const DOC_ORDER: &[&str] = &[
            "dsl/primitives.ts",
            "dsl/section.ts",
            "dsl/geometry2d.ts",
            "dsl/sweeps.ts",
            "dsl/surfaces.ts",
            "dsl/holes.ts",
            "dsl/threads.ts",
            "dsl/gears.ts",
            "dsl/text.ts",
            "dsl/svg.ts",
            "dsl/frames.ts",
            "dsl/shape.ts",
            "dsl/selections.ts",
            "dsl/brief.ts",
            "dsl/checks.ts",
            "dsl/imports.ts",
            "dsl/generative.ts",
            "dsl/build.ts",
        ];
        dsl_submodules.sort_by(|a, b| {
            let pos = |s: &str| DOC_ORDER.iter().position(|&x| x == s).unwrap_or(usize::MAX);
            pos(a).cmp(&pos(b)).then_with(|| a.cmp(b))
        });
    }

    let mut type_files: Vec<String> = vec!["dsl.ts".to_string()];
    type_files.extend(dsl_submodules.iter().cloned());
    for file in ["selectors.ts", "glyphs.ts", "svg-file.ts", "svg-regions.ts"] {
        type_files.push(file.to_string());
    }
    for rel in &type_files {
        println!("cargo:rerun-if-changed={}", app_src.join(rel).display());
    }

    // Generate compile-time source tables for docs.rs and editor_types.rs so
    // both automatically see app/src/dsl.ts and every app/src/dsl/*.ts module.
    let mut generated = String::new();
    generated.push_str("#[allow(dead_code)]\npub const DSL_TYPE_FILES: &[(&str, &str)] = &[\n");
    for rel in &type_files {
        let abs = std::fs::canonicalize(app_src.join(rel))
            .unwrap_or_else(|_| app_src.join(rel));
        generated.push_str(&format!(
            "    ({}, include_str!({})),\n",
            serde_json::to_string(rel).unwrap(),
            serde_json::to_string(&abs.to_string_lossy().to_string()).unwrap(),
        ));
    }
    generated.push_str("];\n\npub const DSL_DOC_SOURCE: &str = concat!(\n");
    for rel in std::iter::once("dsl.ts").chain(dsl_submodules.iter().map(String::as_str)) {
        let abs = std::fs::canonicalize(app_src.join(rel))
            .unwrap_or_else(|_| app_src.join(rel));
        generated.push_str(&format!(
            "    include_str!({}), \"\\n\",\n",
            serde_json::to_string(&abs.to_string_lossy().to_string()).unwrap(),
        ));
    }
    generated.push_str(");\n");
    std::fs::write(out.join("dsl_sources.rs"), generated).expect("writing dsl_sources.rs");

    // An IIFE rather than a module: the sandbox evaluates one script and then
    // reads one global, with no module resolver to implement and no loader to
    // accidentally give a script filesystem reach.
    let entry = out.join("dsl-entry.js");
    std::fs::write(
        &entry,
        format!(
            "import * as dsl from {};\nglobalThis.__parcadDsl = dsl;\n",
            serde_json::to_string(&app_src.join("dsl.ts").to_string_lossy().to_string()).unwrap()
        ),
    )
    .expect("writing the DSL bundle entry point");

    let bundle = out.join("dsl.bundle.js");
    let status = std::process::Command::new("bun")
        .arg("build")
        .arg(&entry)
        .arg("--format=iife")
        .arg("--target=browser")
        .arg("--outfile")
        .arg(&bundle)
        .status();

    match status {
        Ok(status) if status.success() => {}
        Ok(status) => panic!(
            "bundling app/src/dsl.ts for the script sandbox failed ({status}).\n\
             Run it by hand to see why:\n  \
             bun build app/src/dsl.ts --format=iife --target=browser --outfile /tmp/dsl.js"
        ),
        Err(e) => panic!(
            "could not run `bun` to bundle app/src/dsl.ts for the script sandbox: {e}\n\
             The app already needs bun to build its frontend; install it from https://bun.sh \
             and re-run the build."
        ),
    }
}

/// Compile `app/src/modules.ts` — acorn and the rewrite of a project's files —
/// into a second plain-JS file, which the sandbox evaluates only for a script
/// that imports something: the DSL bundle stays what every other part pays for.
fn bundle_modules() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let app_src = manifest.join("../../app/src");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed={}", app_src.join("modules.ts").display());
    println!("cargo:rerun-if-changed={}", manifest.join("../../app/bun.lock").display());

    let entry = out.join("modules-entry.js");
    std::fs::write(
        &entry,
        format!(
            "import {{ readAnchors, readFile, readVariants }} from {};\nglobalThis.__parcadModules = {{ readAnchors, readFile, readVariants }};\n",
            serde_json::to_string(&app_src.join("modules.ts").to_string_lossy().to_string()).unwrap()
        ),
    )
    .expect("writing the modules bundle entry point");
    let bundle = out.join("modules.bundle.js");
    let status = std::process::Command::new("bun")
        .arg("build")
        .arg(&entry)
        .arg("--format=iife")
        .arg("--target=browser")
        .arg("--minify")
        .arg("--outfile")
        .arg(&bundle)
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => panic!(
            "bundling app/src/modules.ts for the script sandbox failed ({status}). It imports acorn: \
             run `bun install --frozen-lockfile` in app/, then build again"
        ),
        Err(e) => panic!("could not run `bun` to bundle app/src/modules.ts for the script sandbox: {e}"),
    }
}
