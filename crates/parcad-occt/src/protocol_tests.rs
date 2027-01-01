use super::*;

#[test]
fn a_worker_serves_only_a_host_of_its_own_sources_and_measured_profile() {
    let build = |profile: &str, source: &str| BuildId { profile: profile.into(), source: source.into() };
    let release = build("release", "a");
    assert_eq!(release.refuse(&build("release", "a")), None);
    assert_eq!(build("iterate", "a").refuse(&build("debug", "a")), None);
    assert!(!release.refuse(&build("iterate", "a")).unwrap().contains("--release"));
    assert!(build("iterate", "a").refuse(&release).unwrap().contains("--release"));
    assert!(release.refuse(&build("release", "b")).unwrap().contains("stale"));
    assert!(!build("debug", "a").refuse(&build("iterate", "b")).unwrap().contains("--release"));
}

/// The exact shape `Shape_geometry_json` (vendored wrapper) emits, held
/// here so a schema drift on either side goes red in a unit test instead
/// of at the first probe of a real file. If this test needs changing, the
/// C++ writer and these structs are being changed together — that is the
/// contract.
#[test]
fn the_wrapper_geometry_schema_deserialises_into_a_step_probe() {
    let json = r#"{"solids":[{"volume_mm3":2000.5,"area_mm2":1187.5,
        "bbox_min":[-5,-5,0],"bbox_max":[5,5,30],
        "faces":[
          {"area_mm2":78.5,"centroid":[0,0,0],"adjacent":[1],
           "surface":{"kind":"plane","origin":[0,0,0],"normal":[0,0,-1]},
           "wires":[{"outer":true,"edges":[
             {"kind":"line","a":[5,5,0],"b":[-5,5,0]},
             {"kind":"circle","center":[0,0,0],"axis":[0,0,1],"radius":5,"a":[-5,5,0],"b":[5,5,0]}
           ]}]},
          {"area_mm2":942.0,"centroid":[0,0,15],"adjacent":[0],
           "surface":{"kind":"nurbs","u_degree":1,"v_degree":1,"rational":false,
           "u_knots":[0,1],"v_knots":[0,1],"u_mults":[2,2],"v_mults":[2,2],
           "poles":[[[5,5,0],[-5,5,30]],[[-5,5,0],[-5,-5,30]]]},
           "wires":[{"outer":true,"edges":[
             {"kind":"other","name":"Geom_BSplineCurve","a":[5,5,0],"b":[-5,5,30],"samples":[[5,5,0],[-5,5,30]]}
           ]}]}
        ]}],"free_faces":0}"#;

    let probe: StepProbe = serde_json::from_str(json).expect("the wrapper schema must parse");
    assert_eq!(probe.solids.len(), 1);
    let solid = &probe.solids[0];
    assert_eq!(solid.faces.len(), 2);
    assert_eq!(solid.faces[0].surface.kind(), "plane");
    assert_eq!(solid.faces[1].surface.kind(), "nurbs");
    let (a, _) = solid.faces[0].wires[0].edges[1].endpoints();
    assert_eq!(a, [-5.0, 5.0, 0.0]);

    // The per-face measurements are part of the contract, not an optional
    // extra: they carry no serde default, so a wrapper that stops emitting
    // one fails here rather than reporting a silent zero area.
    assert_eq!(solid.faces[0].area_mm2, 78.5);
    assert_eq!(solid.faces[0].centroid, [0.0, 0.0, 0.0]);
    assert_eq!(solid.faces[0].adjacent, vec![1]);
    assert_eq!(solid.faces[1].adjacent, vec![0]);
}

/// The same contract for the compact writer, which has its own schema.
///
/// Two writers means two ways to drift. This one is the more dangerous of
/// the pair: it runs on every evaluation rather than on an explicit probe,
/// and `describe_faces` deliberately swallows a parse failure so a bad
/// description cannot fail an otherwise good build. That is the right
/// behaviour and it means drift here is *silent* — the faces simply stop
/// arriving. This test is what makes it loud instead.
#[test]
fn the_wrapper_face_schema_deserialises_into_face_summaries() {
    let json = r#"[
        {"area_mm2":1600,"centroid":[0,0,4],"adjacent":[1,2],
         "surface":{"kind":"plane","direction":[0,0,1]}},
        {"area_mm2":150.796,"centroid":[0,0,0],"adjacent":[0],
         "surface":{"kind":"cylinder","direction":[0,0,1],"radius":3}},
        {"area_mm2":42,"centroid":[1,2,3],"adjacent":[0],
         "surface":{"kind":"nurbs"}}
    ]"#;

    let faces: Vec<FaceSummary> =
        serde_json::from_str(json).expect("the wrapper's face schema must parse");
    assert_eq!(faces.len(), 3);
    assert_eq!(faces[0].surface.kind, "plane");
    assert_eq!(faces[0].surface.direction, Some([0.0, 0.0, 1.0]));
    assert_eq!(faces[0].surface.radius, None);
    assert_eq!(faces[1].surface.radius, Some(3.0));
    assert_eq!(faces[1].adjacent, vec![0]);
    // A B-spline reports neither, and that is the measurement: it has no
    // single direction and no radius, so inventing one would be a lie.
    assert_eq!(faces[2].surface.direction, None);
    assert_eq!(faces[2].surface.radius, None);
}

/// Two bodies are one part: volumes and areas add, and the centre is
/// the volume-weighted one; a surface beside a solid weighs nothing.
#[test]
fn bodies_combine_into_the_part_s_figures() {
    let solid = |v: f64, x: f64| ExactMass { volume_mm3: Some(v), area_mm2: 10.0, centroid: [x, 0.0, 0.0] };
    let sheet = ExactMass { volume_mm3: None, area_mm2: 5.0, centroid: [100.0, 0.0, 0.0] };
    let part = ExactMass::combined(&[solid(1.0, 0.0), solid(3.0, 4.0), sheet]).unwrap();
    assert_eq!(part, ExactMass { volume_mm3: Some(4.0), area_mm2: 25.0, centroid: [3.0, 0.0, 0.0] });
    let sheets = ExactMass::combined(&[sheet, ExactMass { centroid: [0.0; 3], ..sheet }]).unwrap();
    assert_eq!(sheets, ExactMass { volume_mm3: None, area_mm2: 10.0, centroid: [50.0, 0.0, 0.0] });
    assert_eq!(ExactMass::combined(&[]), None);
}

#[test]
fn target_preview_round_trips_over_the_worker_protocol() {
    let response = Response::TargetPreview(TargetPreview {
        node: 3,
        edges: vec![edge_curve(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]).unwrap()],
        vertices: vec![TargetVertex {
            id: "target-vertex@3.0".into(),
            point: [10.0, 0.0, 0.0],
        }],
        edge_count: 1,
        vertex_count: 1,
        provenance: vec!["mount_holes".into()],
    });

    let json = serde_json::to_string(&response).unwrap();
    let decoded: Response = serde_json::from_str(&json).unwrap();
    let Response::TargetPreview(preview) = decoded else {
        panic!("expected a target preview response");
    };
    assert_eq!(preview.node, 3);
    assert_eq!(preview.edges.len(), 1);
    assert_eq!(preview.vertices[0].id, "target-vertex@3.0");
    assert_eq!(preview.provenance, ["mount_holes"]);
}

fn clear(a: &str, b: &str, mm: f64) -> BodyFit {
    BodyFit::measured(a, b, FitReport {
        verdict: "clear".into(),
        interference_mm3: 0.0,
        clearance_mm: Some(mm),
        closest_mm: None,
        depth_mm: None,
        deepest_mm: None,
        contact_mm2: None,
        contact_patches: None,
        contact_center_mm: None,
        gap_mm: None,
        gap_at_mm: None,
        part_bounds: [[0.0; 3]; 2],
        reference_bounds: [[0.0; 3]; 2],
    })
}

fn wanted(exactly: &Exactly, fits: &[BodyFit], references: &[&str]) -> Vec<bool> {
    exactly.wanted(fits, &|name| references.contains(&name))
}

/// A bound settles once that many measured pairs of each group it is
/// in are nearer by more than the rounding a reader ranks at; one that
/// could touch, or that a check names, never does.
#[test]
fn a_bound_settles_only_behind_the_nearest_measured_pairs_of_each_group() {
    let two = Exactly { nearest: 2, ..Exactly::default() };
    let fits = [clear("a", "b", 1.0), clear("a", "c", 2.0), BodyFit::bounded("b", "c", 5.0)];
    assert_eq!(wanted(&two, &fits, &[]), [false, false, false]);
    let close = [clear("a", "b", 1.0), clear("a", "c", 4.999), BodyFit::bounded("b", "c", 5.0)];
    assert_eq!(wanted(&two, &close, &[]), [false, false, true], "4.999 and 5.000 can round alike");
    let one_measured = [clear("a", "b", 1.0), BodyFit::bounded("a", "c", 9.0), BodyFit::bounded("b", "c", 5.0)];
    assert_eq!(wanted(&two, &one_measured, &[]), [false, true, true]);
    assert_eq!(two.sure(&one_measured, &|_| false), [2], "the nearest bound first, and it may settle the other");
    assert_eq!(two.sure(&fits, &|_| false), [0usize; 0]);

    let touching = [clear("a", "b", 0.1), clear("a", "c", 0.2), BodyFit::bounded("b", "c", 0.001)];
    assert_eq!(wanted(&Exactly { nearest: 0, ..Exactly::default() }, &touching, &[]), [false, false, true]);
    let checked = Exactly { nearest: 0, pairs: vec![["c".into(), "b".into()]], ..Exactly::default() };
    assert_eq!(wanted(&checked, &fits, &[]), [false, false, true]);
    assert!(wanted(&Exactly::every(), &fits, &[])[2], "every pair, measured");
}

/// Measuring at once every pair that is sure to be measured settles the same
/// pairs as measuring the nearest wanted one, then looking again.
#[test]
fn the_pairs_measured_at_once_are_those_measured_one_at_a_time() {
    let mut seed = 7u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    let mut rounds = 0;
    for part in 0..300 {
        let bodies = 3 + next(9) as usize;
        let name = |i: usize| format!("b{i}");
        let references = next(4) as usize;
        let reference = |body: &str| (0..references).any(|i| name(i) == body);
        let mut exact = Vec::new();
        let mut bounds = Vec::new();
        for i in 0..bodies {
            for j in i + 1..bodies {
                let clearance = next(40) as f64 * 0.25;
                let mut fit = clear(&name(i), &name(j), clearance);
                if clearance == 0.0 {
                    fit.verdict = "touching".into();
                }
                bounds.push(BodyFit::bounded(&name(i), &name(j), clearance * next(5) as f64 / 4.0));
                exact.push(fit);
            }
        }
        let exactly = Exactly {
            nearest: next(5) as usize,
            bodies: (0..next(3)).map(|i| name(i as usize)).collect(),
            pairs: if next(2) == 0 { vec![] } else { vec![[name(bodies - 1), name(0)]] },
        };
        let mut one_at_a_time = bounds.clone();
        loop {
            let wanted = exactly.wanted(&one_at_a_time, &reference);
            let bound = |i: usize| one_at_a_time[i].clearance_at_least_mm.unwrap_or(0.0);
            let nearest = (0..wanted.len()).filter(|&i| wanted[i]).min_by(|&i, &j| bound(i).total_cmp(&bound(j)));
            let Some(k) = nearest else { break };
            one_at_a_time[k] = exact[k].clone();
        }
        let mut at_once = bounds;
        loop {
            let sure = exactly.sure(&at_once, &reference);
            if sure.is_empty() {
                break;
            }
            rounds += 1;
            sure.into_iter().for_each(|k| at_once[k] = exact[k].clone());
        }
        let said = |fits: &[BodyFit]| serde_json::to_value(fits).unwrap();
        assert_eq!(said(&at_once), said(&one_at_a_time), "part {part}: {exactly:?}");
    }
    assert!(rounds > 300, "no part took a second round: {rounds}");
}

/// The pairs of two references rank after the part's, and the pairs of
/// a body a reply names among themselves: each group has its own nearest.
#[test]
fn each_group_a_reader_ranks_has_its_own_nearest() {
    let one = Exactly { nearest: 1, ..Exactly::default() };
    let fits = [clear("part", "r1", 1.0), BodyFit::bounded("part", "r2", 9.0), BodyFit::bounded("r1", "r2", 9.0)];
    assert_eq!(wanted(&one, &fits, &["r1", "r2"]), [false, false, true], "no pair of two references is measured yet");
    let naming = Exactly { nearest: 1, bodies: vec!["r2".into()], ..Exactly::default() };
    let fits = [clear("part", "r1", 1.0), BodyFit::bounded("part", "r2", 9.0), clear("r1", "r2", 3.0)];
    assert_eq!(wanted(&naming, &fits, &["r1", "r2"]), [false, false, false]);
    let both = Exactly { nearest: 1, bodies: vec!["part".into(), "r2".into()], ..Exactly::default() };
    assert_eq!(wanted(&both, &fits, &["r1", "r2"]), [false, true, false], "a pair of two named bodies is listed first");
}

/// What the host holds is counted against what it wants: pairs it lacks,
/// and bounds the asking wants measured.
#[test]
fn a_host_counts_the_pairs_it_lacks_and_the_bounds_it_wants() {
    let span = |name: &str| BodySpan {
        name: name.into(),
        kind: BodyKind::Solid,
        reference: false,
        faces: 6,
        edges: 12,
        triangle_start: 0,
        triangle_count: 12,
        mass: None,
    };
    let success = Success {
        bodies: vec![span("a"), span("b"), span("c")],
        between: vec![clear("a", "b", 1.0), BodyFit::bounded("a", "c", 7.0)],
        pairs_left: 1,
        ..serde_json::from_value(serde_json::json!({
            "positions": [], "normals": [], "indices": [], "face_runs": [], "faces": [], "edges": [],
            "deflection_mm": 0.01, "kind": "solid", "topology": { "faces": 0, "edges": 0 },
            "timings": { "build_ms": 0, "mesh_ms": 0, "export_ms": 0 }, "step_path": null, "stl_path": null,
        }))
        .unwrap()
    };
    assert_eq!(success.pairs_wanted(&Exactly { nearest: 1, ..Exactly::default() }), 1, "b-c only");
    assert_eq!(success.pairs_wanted(&Exactly { nearest: 1, bodies: vec!["c".into()], ..Exactly::default() }), 2);
    let measured = success.with_pairs_fitted(PairsFitted { between: vec![clear("a", "c", 7.5), clear("b", "c", 8.0)], left: 0 });
    let names: Vec<_> = measured.between.iter().map(|fit| (fit.a.as_str(), fit.b.as_str(), fit.clearance_mm)).collect();
    assert_eq!(names, [("a", "b", Some(1.0)), ("a", "c", Some(7.5)), ("b", "c", Some(8.0))], "a bound gives way to its measure");
}
