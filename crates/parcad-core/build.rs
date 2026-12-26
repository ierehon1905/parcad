//! Hand the release's version to the library as `PARCAD_VERSION`.
//!
//! Every crate of ours stays at 0.0.0: cargo hashes a crate by its version, so a
//! release bump would compile each of them from nothing. See docs/DEV_GOTCHAS.md, "A
//! release bump compiled everything from nothing".
const WORKSPACE: &str = "../../Cargo.toml";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={WORKSPACE}");
    let manifest = std::fs::read_to_string(WORKSPACE).unwrap_or_else(|e| panic!("cannot read {WORKSPACE}: {e}"));
    let version = manifest
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[workspace.package]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("version")?.trim_start().strip_prefix('=')?.trim().strip_prefix('"')?.split('"').next())
        .unwrap_or_else(|| panic!("no version under [workspace.package] in {WORKSPACE}"));
    println!("cargo::rustc-env=PARCAD_VERSION={version}");
}
