//! The worker under the memory cap a hosted server gives it.

/// A sphere of 40 m meshed at 0.01 mm takes gigabytes. The kernel used to write through the null
/// pointer it got instead (OCCT patch 0051), which the host could only call a crash.
#[test]
#[ignore = "needs the kernel worker"]
fn a_build_past_its_memory_cap_says_so() {
    let worker = std::env::var("PARCAD_OCCT_WORKER").expect("the kernel worker: tools/build-worker.sh, then PARCAD_OCCT_WORKER");
    let asked = std::env::temp_dir().join(format!("parcad-past-the-cap-{}.json", std::process::id()));
    let request = serde_json::json!({
        "doc": { "units": "mm", "root": 0, "nodes": [{ "op": "sphere", "r": 20000 }] },
        "deflection": 0.01,
    });
    std::fs::write(&asked, request.to_string()).unwrap();
    let ended = std::process::Command::new("sh")
        .args(["-c", "ulimit -d 700000 && exec \"$0\" \"$1\" < \"$1\"", &worker])
        .arg(&asked)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&asked);
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(!ended.status.success(), "{said}");
    assert!(said.contains("memory allocation of the kernel's failed"), "{}: {said}", ended.status);
}
