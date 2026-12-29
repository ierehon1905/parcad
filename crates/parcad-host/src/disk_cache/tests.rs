use super::entry::{write_entry, TMP_SEQ};
use super::*;
use std::fs::{self, File};
use std::sync::atomic::Ordering;
use std::time::SystemTime;
use parcad_evaluation::checks::{FailedCheck, MechanismReport, MotionPath, MotionReport};
use parcad_evaluation::print::{BodyPrint, PieceReport, PrintFinding};
use std::collections::BTreeMap;
use std::time::Duration;

fn fresh_dir(name: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "parcad-disk-cache-test-{name}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) fn sample_cube_success(deflection_mm: f64) -> parcad_occt::Success {
    let positions: Vec<f32> = (0..8u32)
        .flat_map(|i| [(i & 1) as f32 * 10.0, ((i >> 1) & 1) as f32 * 10.0, ((i >> 2) & 1) as f32 * 10.0])
        .collect();
    let normals = vec![0.0_f32, 0.0, 1.0].repeat(8);
    let indices: Vec<u32> = vec![
        0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4,
        6, 1, 3, 5, 3, 7, 5,
    ];
    serde_json::from_value(serde_json::json!({
        "positions": positions,
        "normals": normals,
        "indices": indices,
        "deflection_mm": deflection_mm,
        "edges": [],
        "topology": { "faces": 6, "edges": 12 },
        "timings": { "build_ms": 12, "mesh_ms": 3, "export_ms": 0 },
        "step_path": null,
        "stl_path": null
    }))
    .unwrap()
}

fn sample_checks() -> ChecksReport {
    let mut poses = BTreeMap::new();
    poses.insert("arm".to_string(), [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    ChecksReport {
        verdict: "failed",
        passed: 2,
        failed: vec![FailedCheck {
            check: "clear base↔lid atLeast 0.5".to_string(),
            mismatch: None,
            between: Some(["base".into(), "lid".into()]),
            also_failing: None,
            measured_mm: Some(0.1),
            measured_mm3: None,
            measured_mm2: None,
            measured: None,
            at: Some([[1.0, 2.0, 3.0], [1.1, 2.0, 3.0]]),
            surface_of: Some("wall".into()),
            opposite_surface_of: Some("lid".into()),
            why: Some("needs clearance".into()),
        }],
        so_far: None,
        motions: vec![
            MotionReport {
                check: "turns arm 0..90".into(),
                verdict: "passed",
                body: "arm".into(),
                path: MotionPath::Turn {
                    axis: [0.0, 0.0, 1.0],
                    at: [0.0, 0.0, 0.0],
                    degrees: [0.0, 90.0],
                },
                least_clearance_mm: Some(1.5),
                against: Some("base".into()),
                at_degrees: Some(45.0),
                at_mm: None,
                closest_mm: Some([[0.0, 0.0, 0.0], [1.5, 0.0, 0.0]]),
                certified_above_mm: Some(1.2),
                deepest_mm: None,
                deepest_at_mm: None,
                touches_from_degrees: None,
                touches_from_mm: None,
                worst_pose: Some([1.0; 16]),
                uncertified: None,
                measurements: 14,
            },
            MotionReport {
                check: "slides pin 0..10".into(),
                verdict: "uncertified",
                body: "pin".into(),
                path: MotionPath::Slide {
                    direction: [1.0, 0.0, 0.0],
                    mm: [0.0, 10.0],
                },
                least_clearance_mm: None,
                against: None,
                at_degrees: None,
                at_mm: Some(5.0),
                closest_mm: None,
                certified_above_mm: None,
                deepest_mm: None,
                deepest_at_mm: None,
                touches_from_degrees: None,
                touches_from_mm: None,
                worst_pose: None,
                uncertified: Some("budget".into()),
                measurements: 3,
            },
        ],
        mechanism: vec![MechanismReport {
            check: "moves drive".into(),
            verdict: "passed",
            kind: "moves",
            movement: None,
            a: Some("arm".into()),
            b: Some("base".into()),
            least_clearance_mm: Some(0.8),
            widest_gap_mm: None,
            deepest_mm: None,
            at_drive: Some(0.5),
            closest_mm: Some([[0.0, 0.0, 0.0], [0.8, 0.0, 0.0]]),
            poses,
            certified_above_mm: Some(0.6),
            certified_gap_below_mm: None,
            certified_depth_below_mm: None,
            uncertified: None,
            measurements: 22,
        }],
    }
}

fn sample_print_check() -> PrintCheck {
    PrintCheck {
        verdict: "flagged",
        failed: Vec::new(),
        flagged: vec![PrintFinding {
            kind: "thin",
            what: "a 0.5 mm wall".into(),
            fix: "thicken it".into(),
            body: Some("base".into()),
            thickness_mm: Some(0.5),
            thin_kind: Some("wall"),
            removed_mm3: None,
            unsupported_mm2: None,
            at: Some([1.0, 2.0, 3.0]),
            opposite: Some([1.5, 2.0, 3.0]),
            between: Some(["inner".into(), "outer".into()]),
            pieces: vec![PieceReport {
                size: [10.0, 10.0, 10.0],
                bounds_min: [0.0, 0.0, 0.0],
                bounds_max: [10.0, 10.0, 10.0],
                volume_mm3: 1000.0,
                above_bed_mm: 0.0,
            }],
            faces: vec![1, 4],
        }],
        tricks: vec![PrintFinding {
            kind: "trick",
            what: "teardrop".into(),
            fix: "".into(),
            body: None,
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: vec![2],
        }],
        supports: None,
        unlisted: 1,
        thinnest: None,
        bodies: vec![serde_json::from_value::<BodyPrint>(serde_json::json!({
            "body": "part",
            "up": "+z",
            "declared": false,
            "bed_mm2": 100.0,
            "footprint_fraction": 1.0,
            "unsupported_mm2": 12.5,
            "overhanging_faces": 1,
            "overhangs": [{
                "tag": "ledge",
                "surface": "plane",
                "angle_deg": 0.0,
                "exact": true,
                "area_mm2": 12.5,
                "at": [5.0, 5.0, 4.0],
                "span_mm": 5.0,
                "height_mm": 4.0
            }],
            "bridges": [{
                "span_mm": 5.0,
                "drop_mm": 4.0,
                "at": [5.0, 5.0, 4.0]
            }],
            "support_mm3": 50.0,
            "sampled": false
        }))
        .unwrap()],
        not_printed: None,
        floor_mm: 0.3,
        minimum_mm: 0.8,
        overhang_deg: 45.0,
        overhang_deg_from: "the default, the slicers' usual",
        samples: 2000,
        note: "",
    }
}

#[test]
fn round_trip_success_measures_checks_and_print_check() {
    let dir = fresh_dir("round-trip");
    let made_by = MadeBy::this_host().unwrap();
    let success = sample_cube_success(0.01);
    let measures = parcad_evaluation::measure_mesh(&success).unwrap();
    let checks = sample_checks();
    let print_check = sample_print_check();

    let original = CachedBuild {
        success: Arc::new(success.clone()),
        measures: Some(Arc::new(measures.clone())),
        checks: Some(checks.clone()),
        print_check: Some(Some(print_check.clone())),
        wall_ms: 423,
    };

    let key = "tenant:cube-round-trip";
    let shown = parcad_occt::Options::default().deflection;
    let hash = cache_hash(&made_by, key, DeflectionKey::Showing(shown.to_bits()));
    write_entry(&dir, &hash, &original, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES).unwrap();

    let loaded = load_from(&dir, &made_by, key, MeshFor::Showing, shown)
        .expect("showing lookup must hit");
    assert_eq!(loaded.wall_ms, 423);
    assert_eq!(loaded.success.positions, success.positions);
    assert_eq!(loaded.success.normals, success.normals);
    assert_eq!(loaded.success.indices, success.indices);
    assert_eq!(
        serde_json::to_value(&loaded.success).unwrap(),
        serde_json::to_value(&success).unwrap()
    );
    let expected_measures: MeshMeasures =
        serde_json::from_slice(&serde_json::to_vec(&measures).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded.measures).unwrap(),
        serde_json::to_value(&Some(expected_measures)).unwrap()
    );
    let cube_doc = crate::service::parse_graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{ "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }]
    }))
    .unwrap();
    let snap_orig = parcad_evaluation::snapshot_with(&cube_doc, &success, &measures, 423, false).unwrap();
    let snap_loaded = parcad_evaluation::snapshot_with(
        &cube_doc,
        &loaded.success,
        loaded.measures.as_ref().unwrap(),
        loaded.wall_ms,
        false,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&snap_loaded).unwrap(),
        serde_json::to_value(&snap_orig).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&loaded.checks).unwrap(),
        serde_json::to_value(&Some(checks)).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&loaded.print_check).unwrap(),
        serde_json::to_value(&Some(Some(print_check))).unwrap()
    );

    // A Showing entry also satisfies an Overview lookup.
    assert!(load_from(&dir, &made_by, key, MeshFor::Overview, shown).is_some());

    // Verify `Some(None)` (judged surface with no print check) survives distinctly from `None`.
    let surface_key = "tenant:surface";
    let surface_hash = cache_hash(&made_by, surface_key, DeflectionKey::Showing(shown.to_bits()));
    let surface_build = CachedBuild {
        success: Arc::new(success),
        measures: None,
        checks: None,
        print_check: Some(None),
        wall_ms: 17,
    };
    write_entry(&dir, &surface_hash, &surface_build, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES).unwrap();
    let loaded_surface = load_from(&dir, &made_by, surface_key, MeshFor::Showing, shown).unwrap();
    assert!(matches!(loaded_surface.print_check, Some(None)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn another_program_or_a_corrupt_file_is_a_miss() {
    let dir = fresh_dir("corrupt");
    let made_by = MadeBy::this_host().unwrap();
    let another_kernel = MadeBy { worker: "another".into(), ..made_by.clone() };
    let judged_otherwise = MadeBy { host: "another".into(), ..made_by.clone() };
    let shown = parcad_occt::Options::default().deflection;
    let key = "tenant:mismatch";
    let success = sample_cube_success(0.01);
    let build = CachedBuild {
        success: Arc::new(success),
        measures: None,
        checks: None,
        print_check: None,
        wall_ms: 10,
    };
    let hash = cache_hash(&made_by, key, DeflectionKey::Showing(shown.to_bits()));
    write_entry(&dir, &hash, &build, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES).unwrap();

    // The same graph through a rebuilt kernel, or judged by other rules, is another build.
    assert!(load_from(&dir, &another_kernel, key, MeshFor::Showing, shown).is_none());
    assert!(load_from(&dir, &judged_otherwise, key, MeshFor::Showing, shown).is_none());

    // Truncated file returns None cleanly without panicking.
    let path = entry_path(&dir, &hash);
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(load_from(&dir, &made_by, key, MeshFor::Showing, shown).is_none());

    // Garbage bytes return None cleanly without panicking.
    fs::write(&path, b"not zstd at all").unwrap();
    assert!(load_from(&dir, &made_by, key, MeshFor::Showing, shown).is_none());

    // Valid zstd wrapping bad magic returns None cleanly.
    let bad = zstd::stream::encode_all(&b"NOPE12345678901234567890"[..], 3).unwrap();
    fs::write(&path, bad).unwrap();
    assert!(load_from(&dir, &made_by, key, MeshFor::Showing, shown).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn overview_entry_never_satisfies_showing_lookup() {
    let dir = fresh_dir("overview-isolation");
    let made_by = MadeBy::this_host().unwrap();
    let shown = parcad_occt::Options::default().deflection;
    let key = "tenant:coarse";
    let build = CachedBuild {
        success: Arc::new(sample_cube_success(0.05)),
        measures: None,
        checks: None,
        print_check: None,
        wall_ms: 5,
    };
    let hash = cache_hash(&made_by, key, DeflectionKey::Overview);
    write_entry(&dir, &hash, &build, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES).unwrap();

    assert!(load_from(&dir, &made_by, key, MeshFor::Showing, shown).is_none());
    assert!(load_from(&dir, &made_by, key, MeshFor::Overview, shown).is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn eviction_prunes_oldest_files_under_tight_byte_cap() {
    let dir = fresh_dir("eviction");
    let made_by = MadeBy::this_host().unwrap();
    let shown = parcad_occt::Options::default().deflection;

    // Build a mildly incompressible payload so each file has a predictable size (~2-4 KiB).
    let mut success = sample_cube_success(0.01);
    success.positions = (0..1500u32).map(|i| (i.wrapping_mul(2654435761) as f32) * 1e-6).collect();
    let build = CachedBuild {
        success: Arc::new(success),
        measures: None,
        checks: None,
        print_check: None,
        wall_ms: 5,
    };

    let h1 = cache_hash(&made_by, "k1", DeflectionKey::Showing(shown.to_bits()));
    let h2 = cache_hash(&made_by, "k2", DeflectionKey::Showing(shown.to_bits()));
    let h3 = cache_hash(&made_by, "k3", DeflectionKey::Showing(shown.to_bits()));

    // Write first file uncapped to measure its exact compressed size.
    write_entry(&dir, &h1, &build, u64::MAX, usize::MAX).unwrap();
    let one_size = fs::metadata(entry_path(&dir, &h1)).unwrap().len();
    assert!(one_size > 100);

    // Give h1 an older mtime, h2 middle, h3 newest.
    let now = SystemTime::now();
    File::options()
        .write(true)
        .open(entry_path(&dir, &h1))
        .unwrap()
        .set_modified(now - Duration::from_secs(120))
        .unwrap();

    // Cap = 2.6 * one_size -> 80% = 2.08 * one_size -> keeps 2 newest (h2, h3) and evicts oldest (h1).
    let cap = (one_size * 26) / 10;
    write_entry(&dir, &h2, &build, cap, 128).unwrap();
    File::options()
        .write(true)
        .open(entry_path(&dir, &h2))
        .unwrap()
        .set_modified(now - Duration::from_secs(60))
        .unwrap();

    write_entry(&dir, &h3, &build, cap, 128).unwrap();

    assert!(!entry_path(&dir, &h1).exists(), "oldest file should be evicted");
    assert!(entry_path(&dir, &h2).exists(), "middle file should remain");
    assert!(entry_path(&dir, &h3).exists(), "newest file should remain");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_left_half_written_is_removed_and_one_being_written_is_not() {
    let dir = fresh_dir("abandoned");
    fs::create_dir_all(&dir).unwrap();
    let abandoned = dir.join(".tmp-1-0");
    let under_way = dir.join(".tmp-2-0");
    fs::write(&abandoned, b"half").unwrap();
    fs::write(&under_way, b"half").unwrap();
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    fs::OpenOptions::new().write(true).open(&abandoned).unwrap().set_modified(two_hours_ago).unwrap();
    let build = CachedBuild {
        success: Arc::new(sample_cube_success(0.01)),
        measures: None,
        checks: None,
        print_check: None,
        wall_ms: 1,
    };
    write_entry(&dir, "whole", &build, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES).unwrap();
    assert!(!abandoned.exists());
    assert!(under_way.exists());
    let _ = fs::remove_dir_all(&dir);
}

/// A worker put in place after a part was built did not build it.
#[test]
fn a_build_is_kept_under_the_programs_that_made_it() {
    let dir = fresh_dir("made-by");
    crate::projects::tests::scoped(|_| {
        with_dir(Some(dir.clone()), || {
            let now = MadeBy::this_host().unwrap();
            let before = MadeBy { worker: "replaced since".into(), ..now.clone() };
            let shown = parcad_occt::Options::default().deflection;
            let build = CachedBuild {
                success: Arc::new(sample_cube_success(shown)),
                measures: None,
                checks: None,
                print_check: None,
                wall_ms: 1,
            };
            save_async(&before, "part", shown, build);
            flush();
            assert!(load(&now, "part", MeshFor::Showing, shown).is_none());
            assert!(load(&before, "part", MeshFor::Showing, shown).is_some());
        });
    });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn service_evaluate_first_hits_disk_cache_with_zero_worker_calls() {
    let dir = fresh_dir("service-hit");
    crate::projects::tests::scoped(|_| {
        let _cache = crate::service::tests::own_build_cache(&[&crate::tenant::current()]);
        let doc = crate::service::parse_graph(serde_json::json!({
            "units": "mm",
            "root": 0,
            "nodes": [{ "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }]
        }))
        .unwrap();

        let graph = serde_json::to_string(&doc).unwrap();
        let key = crate::tenant::key(&graph);
        let shown = parcad_occt::Options::default().deflection;
        let success = sample_cube_success(shown);
        let measures = parcad_evaluation::measure_mesh(&success).unwrap();
        let print_check = sample_print_check();

        with_dir(Some(dir.clone()), || {
            save_async(
                &MadeBy::this_host().unwrap(),
                &key,
                shown,
                CachedBuild {
                    success: Arc::new(success.clone()),
                    measures: Some(Arc::new(measures)),
                    checks: None,
                    print_check: Some(Some(print_check)),
                    wall_ms: 77,
                },
            );
            flush();

            crate::service::tests::reset_kernel_calls();
            let evaluated = crate::service::evaluate_first(&doc, None)
                .expect("disk cache hit should succeed without worker");
            assert_eq!(crate::service::tests::kernel_calls(), 0);
            assert!(evaluated.snapshot.reused_build);
            assert!(evaluated.measuring.is_empty());
            assert_eq!(evaluated.positions, success.positions);
            assert!(evaluated.snapshot.verdicts.print_check.is_some());
        });
    });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the kernel worker"]
fn cold_evaluate_first_and_measure_next_reloads_from_disk_after_memory_clear() {
    let dir = fresh_dir("worker-round-trip");
    crate::projects::tests::scoped(|_| {
        let part = crate::service::parse_graph(serde_json::json!({
            "units": "mm",
            "root": 4,
            "checks": [{ "clear": ["base", "lid"], "atLeast": 0.5 }],
            "nodes": [
                { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 4 } },
                { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 2 } },
                { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 5 } },
                { "op": "cylinder", "r": 2, "h": 6 },
                { "op": "bodies", "bodies": [
                    { "name": "base", "child": 0 },
                    { "name": "lid", "child": 2 }
                ] }
            ]
        }))
        .unwrap();

        let comparable = |snapshot: &crate::service::EvaluationSnapshot| {
            let mut value = serde_json::to_value(snapshot).unwrap();
            for k in ["kernel_ms", "reused_build"] {
                value.as_object_mut().unwrap().remove(k);
            }
            value
        };

        with_dir(Some(dir.clone()), || {
            let cache = crate::service::tests::own_build_cache(&[&crate::tenant::current()]);
            crate::service::tests::reset_kernel_calls();
            let first = crate::service::evaluate_first(&part, None)
                .expect("cold evaluate_first should succeed");
            assert!(!first.snapshot.reused_build);
            assert!(crate::service::tests::kernel_calls() > 0);

            let last = loop {
                let step = crate::service::measure_next(&part)
                    .expect("measure_next should succeed");
                if step.measuring.is_empty() {
                    break step.snapshot;
                }
            };
            assert!(last.verdicts.checks.is_some());
            assert!(last.verdicts.print_check.is_some());
            assert!(!last.between_bodies.is_empty());

            // Wait for background disk persistence to finish, then clear in-memory BUILDS.
            flush();
            drop(cache);
            let _fresh_cache = crate::service::tests::own_build_cache(&[&crate::tenant::current()]);

            // Reloading should hit disk cache with zero worker calls and everything populated.
            crate::service::tests::reset_kernel_calls();
            let reloaded = crate::service::evaluate_first(&part, None)
                .expect("disk-cached evaluate_first should succeed");
            assert_eq!(
                crate::service::tests::kernel_calls(),
                0,
                "disk cache hit must not invoke the kernel worker"
            );
            assert!(reloaded.snapshot.reused_build);
            assert!(reloaded.measuring.is_empty());
            assert_eq!(comparable(&reloaded.snapshot), comparable(&last));
        });
    });
    let _ = fs::remove_dir_all(&dir);
}

/// A hosted account's folder expires and is deleted whole, so nothing of it is kept outside.
#[test]
fn a_hosted_account_keeps_nothing_on_disk() {
    let dir = fresh_dir("hosted");
    let tenants = fresh_dir("hosted-tenants");
    with_dir(Some(dir.clone()), || {
        assert_eq!(cache_dir().as_deref(), Some(dir.as_path()));
        let account = crate::tenant::tests::hosted_at("kept-nowhere", &tenants);
        assert_eq!(crate::tenant::scope(account, cache_dir), None);
    });
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&tenants);
}
