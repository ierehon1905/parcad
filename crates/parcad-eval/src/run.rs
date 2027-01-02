//! Script in, observation out.

use crate::case::{check_pairs, BetweenExpect, BodyExpect, BriefExpect, ChecksExpect, CollisionExpect, Mismatch, Observed, OverhangExpect, RefusalKind, Tolerance, TreatmentExpect, UnevenExpect};
use anyhow::{Context, Result};
use parcad_core::graph::Doc;
use parcad_occt::protocol::LoosestGap;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Either the part was measured, or the evaluation refused and said why.
pub enum Outcome {
    Measured(Observed),
    Refused { kind: RefusalKind, message: String },
}

/// Run a DSL script through bun and parse the intent graph it prints.
///
/// Shelling out to `tools/run.ts` rather than reading a checked-in `.json` is
/// deliberate: it puts `app/src/dsl.ts` under test, and it is the same command
/// a person runs by hand. The cost is that the harness needs bun on PATH, which
/// the error below says outright.
///
/// With it come the holes the script's hole helpers sized, which the graph
/// does not carry.
pub fn build_doc(root: &Path, script: &str, variant: Option<&str>) -> Result<(Doc, Vec<parcad_evaluation::SizedHole>)> {
    let script_path = root.join(script);
    if !script_path.exists() {
        anyhow::bail!("no such script: {}", script_path.display());
    }

    let out = Command::new("bun")
        .arg("tools/run.ts")
        .arg(script)
        .arg("--holes")
        .args(variant.iter().flat_map(|variant| ["--variant", variant]))
        .current_dir(root)
        .output()
        .with_context(|| {
            "could not run `bun`. The eval corpus runs DSL scripts through \
             tools/run.ts; install bun (https://bun.sh) or run the harness on a \
             machine that has it"
                .to_string()
        })?;

    if !out.status.success() {
        anyhow::bail!(
            "bun tools/run.ts {script} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    #[derive(serde::Deserialize)]
    struct Printed {
        graph: serde_json::Value,
        holes: Vec<parcad_evaluation::SizedHole>,
    }
    let printed: Printed = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("parsing the graph {script} produced"))?;
    let doc = parcad_core::envelope::parse_doc(printed.graph)
        .map_err(|e| anyhow::anyhow!("reading the graph {script} produced: {e}"))?;
    Ok((doc, printed.holes))
}

/// Measure through OpenCASCADE, in the isolated worker.
pub fn run_brep(doc: &Doc, sized: &[parcad_evaluation::SizedHole], timeout: std::time::Duration, mesh_for: parcad_occt::MeshFor) -> Outcome {
    let opts = parcad_occt::Options { timeout, mesh_for, ..Default::default() };
    let s = match parcad_occt::evaluate(doc, &opts) {
        Ok(s) => s,
        Err(e) => {
            let kind = match &e {
                parcad_occt::OcctError::Rejected { .. } => RefusalKind::Rejected,
                // The corpus starts its workers with no memory cap, so this is
                // a worker stopped by the system, which is what a crash records.
                parcad_occt::OcctError::Crashed { .. } | parcad_occt::OcctError::OutOfMemory { .. } => {
                    RefusalKind::Crashed
                }
                parcad_occt::OcctError::TimedOut { .. } => RefusalKind::TimedOut,
                parcad_occt::OcctError::Host(_) => RefusalKind::Host,
            };
            return Outcome::Refused {
                kind,
                message: e.to_string(),
            };
        }
    };

    // Weld first. OCCT triangulates face by face, so an unwelded mesh reports
    // thousands of "bad edges" on a perfectly closed solid and every mass
    // property computed from it is wrong.
    // The part's own mesh, as every file and whole-part number reads it.
    let (vertices, triangles) = s.part_mesh();
    let tess = parcad_core::mesh::Tessellation {
        vertices,
        triangles,
        resolution_mm: s.deflection_mm,
    }
    .welded();

    let stats = tess.stats();
    let Some(bounds) = parcad_core::measure::Aabb::from_points(&tess.vertices) else {
        return Outcome::Refused {
            kind: RefusalKind::Host,
            message: "the kernel returned a mesh with no vertices".into(),
        };
    };
    // The figures the reply reports: the B-rep's, or the mesh's where it says so.
    let (mass, from_mesh) =
        parcad_occt::protocol::mass_or(s.mass.as_ref(), parcad_core::measure::mass_properties(&tess.vertices, &tess.triangles));
    let size = bounds.size();
    let (tags, unlocated_tags) = locate_tags(&s);
    let checks = match judge_checks(doc, &s, timeout) {
        Ok(checks) => checks,
        Err(message) => return Outcome::Refused { kind: RefusalKind::Host, message },
    };
    let brief = match judge_brief(doc, &s) {
        Ok(brief) => brief,
        Err(message) => return Outcome::Refused { kind: RefusalKind::Host, message },
    };

    let kinds: Vec<bool> = if s.bodies.is_empty() {
        vec![s.kind.is_solid()]
    } else {
        s.bodies.iter().filter(|b| !b.reference).map(|b| b.kind.is_solid()).collect()
    };
    let kind = if kinds.iter().all(|k| *k) {
        "solid"
    } else if kinds.iter().any(|k| *k) {
        "mixed"
    } else {
        "surface"
    };
    let drawn = s.edges.iter().filter(|e| !e.body.as_deref().is_some_and(|b| s.reference_bodies().contains(&b)));
    Outcome::Measured(Observed {
        size: [size.x, size.y, size.z],
        kind: kind.to_owned(),
        free_edges: s.surfaces.iter().map(|m| m.free_edges).sum(),
        free_edge_length_mm: s.surfaces.iter().map(|m| m.free_edge_length_mm).sum(),
        thickened_mm: s.thickened_mm.map(|w| [w.min, w.max]),
        offset_mm: s.offset_mm.map(|w| [w.min, w.max]),
        volume_mm3: mass.volume_mm3,
        volume_from_mesh: from_mesh,
        area_mm2: mass.area_mm2,
        triangles: stats.triangles,
        watertight: stats.watertight,
        faces: Some(s.topology.faces),
        edges: Some(s.topology.edges),
        curves: Some(drawn.clone().count()),
        tangent_curves: Some(drawn.filter(|e| e.tangent).count()),
        bodies: stats.bodies,
        voids: stats.voids,
        stands_on: tess.bed_contact(),
        deviation_mm: s.deviation_mm,
        resolution_mm: s.deflection_mm,
        requires: doc.requires.iter().map(|r| r.feature.clone()).collect(),
        curve_bound: doc.stated_curve_bound(),
        loft_wall_mm: s.loft_wall_mm.map(|w| [w.min, w.max]),
        facet_sag_mm: s.facet_sag_mm,
        curvature_jump_per_mm: s.curvature_jump_per_mm,
        tags,
        unlocated_tags,
        // The same slice-and-measure the app's reply uses, for the same
        // reason `locate_tags` is: a corpus pinning numbers the wire never
        // carries is pinning the wrong numbers.
        named_bodies: parcad_occt::measure_bodies(&s)
            .into_iter()
            .map(|b| {
                let size = b.bounds.size();
                (
                    b.name,
                    BodyExpect {
                        reference: b.reference,
                        size: [size.x, size.y, size.z],
                        volume_mm3: b.mass.volume_mm3,
                        faces: b.faces,
                        edges: b.edges,
                        watertight: b.stats.watertight,
                        pieces: b.stats.bodies,
                        voids: b.stats.voids,
                    },
                )
            })
            .collect(),
        checks,
        brief,
        collisions: s
            .collisions
            .iter()
            .map(|c| (format!("{}/{}", c.cut, c.feature), CollisionExpect { target: c.target.clone(), removed_mm3: c.removed_mm3 }))
            .collect(),
        treatments: parcad_evaluation::treatments(doc, &s.treatment_edges).iter().map(TreatmentExpect::from).collect(),
        uneven_finish: s.uneven_finish.iter().map(|found| UnevenExpect::from(&parcad_evaluation::FinishFinding::of(found))).collect(),
        anchors: s.anchors.iter().map(|a| crate::case::AnchorExpect::from(&parcad_evaluation::AnchorReport::of(a))).collect(),
        holes: parcad_evaluation::holes::hole_reports(sized, &parcad_evaluation::holes::Built { doc, faces: &s.faces, edges: &s.edges })
            .0
            .iter()
            .map(crate::case::HoleExpect::from)
            .collect(),
        unmirrored: parcad_evaluation::SymmetryReport::of(&s.unmirrored, None).map(|report| report.unmirrored.into_iter().map(|pair| pair.what).collect()).unwrap_or_default(),
        joints: parcad_evaluation::JointsReport::of(doc, &s.joints, &s.dropped_in, &parcad_evaluation::body_reports(&s).1).map(|report| report.joints.into_iter().map(|joint| joint.what).collect()).unwrap_or_default(),
        openings: parcad_evaluation::OpeningsReport::of(doc, &s.openings, &s.loosest, &s.faces, sized).map(|report| report.unchecked).unwrap_or_default(),
        overhang: s
            .overhang
            .iter()
            .map(|o| (o.body.clone().unwrap_or_else(|| "part".to_string()), OverhangExpect::from(o)))
            .collect(),
        between_bodies: pairs_of(&s.between, &s.loosest),
        made_by: s
            .faces
            .iter()
            .map(|face| {
                let named = |chain: &Vec<u32>| chain.iter().map(|&node| doc.op_name(node as usize).unwrap_or_else(|e| e.to_string())).collect();
                (face.centroid, face.made_by.iter().map(named).collect())
            })
            .collect(),
        made_by_faults: parcad_occt::protocol::made_by_faults(doc, &s.faces),
    })
}

/// Each pair as a case records it, by `a/b`.
fn pairs_of(between: &[parcad_occt::BodyFit], loosest: &[LoosestGap]) -> BTreeMap<String, BetweenExpect> {
    between.iter().map(|f| (format!("{}/{}", f.a, f.b), expect_of(f, loosest))).collect()
}

fn expect_of(f: &parcad_occt::BodyFit, loosest: &[LoosestGap]) -> BetweenExpect {
    BetweenExpect {
        verdict: f.verdict.clone(),
        clearance_mm: f.clearance_mm,
        interference_mm3: f.interference_mm3,
        depth_mm: f.depth_mm,
        contact_mm2: f.contact_mm2,
        contact_patches: f.contact_patches,
        gap_mm: f.gap_mm,
        loosest_mm: parcad_evaluation::loosest_fit(loosest, &f.a, &f.b).map(|gap| gap.mm),
        press_fit: f.press_fit.as_ref().map(crate::case::PressFitExpect::of),
    }
}

/// The part written as STEP and read back, held to the built part's faces,
/// volume, area and place, and its text to the graph's names and colours.
/// See `Expect::step_reads_back`.
pub fn step_read_back(doc: &Doc, timeout: std::time::Duration, built: &Observed) -> Vec<Mismatch> {
    /// How far a file's volume and area may be from the part's, as a share of
    /// it: the writer holds a curve it has to convert to 1e-7 mm.
    const SAME_SHARE: f64 = 1e-5;
    /// And the middle of its faces, in mm.
    const SAME_PLACE_MM: f64 = 1e-3;
    let title = parcad_occt::StepTitle { part: NAMED_TO_ESCAPE.into(), file: "корпус 'левый' 🙂.step".into() };
    let path = std::env::temp_dir().join(format!("parcad-eval-{}-{:p}.step", std::process::id(), built));
    let opts = parcad_occt::Options { timeout, step_path: Some(path.clone()), step_title: title.clone(), ..Default::default() };
    let read = parcad_occt::evaluate(doc, &opts)
        .and_then(|part| Ok((part, parcad_occt::probe_step(&path, &parcad_occt::Options { timeout, ..Default::default() })?)));
    let text = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    let fail = |detail: String| vec![Mismatch { field: "step_reads_back".into(), detail }];
    let (part, read) = match read {
        Ok(both) => both,
        Err(e) => return fail(e.to_string()),
    };
    let faces = read.free_faces + read.solids.iter().map(|solid| solid.faces.len()).sum::<usize>();
    let volume = read.solids.iter().map(|solid| solid.volume_mm3).sum::<f64>();
    // A mesh's volume is reported where the integral misreads a face, and the file's is the integral.
    let encloses = built.kind == "solid" && !built.volume_from_mesh;
    if built.faces != Some(faces) || (encloses && (volume - built.volume_mm3).abs() > SAME_SHARE * built.volume_mm3.abs()) {
        return fail(format!(
            "the file holds {faces} faces and {volume:.3} mm³; the part has {} and {:.3} mm³",
            built.faces.unwrap_or_default(),
            built.volume_mm3
        ));
    }
    // Not by its box, which the kernel draws up to 4 mm wide of a fitted face. A probe lists no face of no solid.
    if read.free_faces == 0 {
        let references = part.reference_bodies();
        let of_part = part.faces.iter().filter(|face| !face.body.as_deref().is_some_and(|body| references.contains(&body)));
        let (area, middle) = area_and_middle(of_part.map(|face| (face.area_mm2, face.centroid)));
        let (read_area, read_middle) = area_and_middle(read.solids.iter().flat_map(|solid| &solid.faces).map(|face| (face.area_mm2, face.centroid)));
        if (read_area - area).abs() > SAME_SHARE * area || (0..3).any(|axis| (read_middle[axis] - middle[axis]).abs() > SAME_PLACE_MM) {
            return fail(format!("the file's faces are {read_area:.3} mm² about {read_middle:.4?}; the part's are {area:.3} mm² about {middle:.4?}"));
        }
    }
    match text.map_err(anyhow::Error::from).and_then(|text| says_what_it_holds(&text, doc, &title)) {
        Ok(()) => Vec::new(),
        Err(e) => fail(format!("{e:#}")),
    }
}

/// The faces' area together, and the point it balances on.
fn area_and_middle(faces: impl Iterator<Item = (f64, [f64; 3])>) -> (f64, [f64; 3]) {
    let (area, moment) = faces.fold((0.0, [0.0; 3]), |(area, moment), (face, at)| (area + face, [0, 1, 2].map(|axis| moment[axis] + face * at[axis])));
    (area, moment.map(|m| m / area))
}

/// A name ISO 10303-21 has to encode, and once encoded longer than a line of OCCT's writer.
const NAMED_TO_ESCAPE: &str = r"Корпус прибора с крышкой, 'левый' \X2\ 🙂";

/// Hold a STEP file's text to `title` and to the names and colours of `doc`'s bodies.
fn says_what_it_holds(text: &str, doc: &Doc, title: &parcad_occt::StepTitle) -> Result<()> {
    use crate::step_text::{read, StepBody, StepText};
    let file = read(text)?;
    let colours = doc.body_materials().into_iter().map(|material| material.and_then(|material| material.rgb()));
    let wanted: Vec<(String, Option<[u8; 3]>)> = match doc.bodies() {
        None => vec![title.part.clone()].into_iter().zip(colours).collect(),
        Some(bodies) => bodies.iter().zip(colours).filter(|(body, _)| !body.reference).map(|(body, colour)| (body.name.clone(), colour)).collect(),
    };
    let several = wanted.len() > 1;
    let expected = StepText {
        description: vec![title.part.clone(), "Made with ParCAD, parcad.dev".into()],
        file: title.file.clone(),
        author: vec![String::new()],
        organization: vec![String::new()],
        system: format!("ParCAD {}", parcad_core::envelope::HOST_VERSION),
        assembly: several.then(|| title.part.clone()),
        placed: if several { wanted.iter().map(|(name, _)| name.clone()).collect() } else { Vec::new() },
        // As many solids as the body is in pieces, each in its colour.
        bodies: wanted
            .into_iter()
            .zip(file.bodies.iter().map(|body| body.colours.len()).chain(std::iter::repeat(1)))
            .map(|((name, colour), pieces)| StepBody { name, colours: vec![colour; pieces] })
            .collect(),
        time: file.time.clone(),
    };
    anyhow::ensure!(file == expected, "the file says {file:?}; the part is {expected:?}");
    let shape: String = file.time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    anyhow::ensure!(shape == "0000-00-00T00:00:00+00:00", "{:?} is no time ISO 8601 writes in UTC", file.time);
    Ok(())
}

/// The body pairs measured as a host measures them — the nearest and the
/// checked exactly, the rest bounded — on a worker that holds nothing, and
/// when `carried`, over three requests as a host out of kernel time makes
/// them. Held to `plain`, the one evaluate that measured every pair: each
/// pair measured must be measured to the same bits, each bound must be a
/// clear pair's and at most its clearance, and every pair among the nearest
/// of its group, or that a check reads, must be measured.
pub fn bounded_pairs(doc: &Doc, timeout: std::time::Duration, plain: &BTreeMap<String, BetweenExpect>, carried: bool) -> Vec<Mismatch> {
    let field = "pairs_bounded";
    let failed = |detail: String| vec![Mismatch { field: field.into(), detail }];
    let exactly = parcad_evaluation::pairs_exactly(doc, &[]);
    let opts = || parcad_occt::Options { timeout, uncached: true, exactly: Some(exactly.clone()), ..Default::default() };
    let bounded = match parcad_occt::evaluate(doc, &opts()) {
        Ok(s) if s.pairs_left == 0 => s,
        Ok(s) => return failed(format!("an evaluate with time to spare left {} pairs unsettled", s.pairs_left)),
        Err(e) => return failed(format!("the evaluate that bounds the far pairs: {e}")),
    };
    let mut out = Vec::new();
    let mismatch = |out: &mut Vec<Mismatch>, pair: &str, detail: String| out.push(Mismatch { field: format!("{field}.{pair}"), detail });
    if bounded.between.len() != plain.len() {
        out.extend(failed(format!("{} pairs settled, where every one of the {} is", bounded.between.len(), plain.len())));
    }
    let settled: BTreeMap<String, &parcad_occt::BodyFit> = bounded.between.iter().map(|f| (format!("{}/{}", f.a, f.b), f)).collect();
    for (pair, fit) in &settled {
        let Some(want) = plain.get(pair) else {
            mismatch(&mut out, pair, "no such pair was measured in the plain evaluate".into());
            continue;
        };
        match fit.clearance_at_least_mm {
            None if expect_of(fit, &bounded.loosest) != *want => {
                mismatch(&mut out, pair, format!("measured {:?} here, {want:?} measuring every pair", expect_of(fit, &bounded.loosest)));
            }
            Some(bound) if want.verdict != "clear" || want.clearance_mm.is_none_or(|clearance| clearance < bound) => mismatch(
                &mut out,
                pair,
                format!("bounded at {bound} mm, where it is {} at {:?} mm", want.verdict, want.clearance_mm),
            ),
            _ => {}
        }
    }
    let references = doc.reference_bodies();
    let both_references = |pair: &str| pair.split_once('/').is_some_and(|(a, b)| references.contains(&a) && references.contains(&b));
    for group in [false, true] {
        let mut clear: Vec<(f64, &String)> = plain
            .iter()
            .filter(|(pair, want)| both_references(pair) == group && want.verdict == "clear")
            .filter_map(|(pair, want)| Some((want.clearance_mm?, pair)))
            .collect();
        clear.sort_by(|x, y| x.0.total_cmp(&y.0));
        let last = clear.get(exactly.nearest - 1).map_or(f64::INFINITY, |(clearance, _)| *clearance);
        for (clearance, pair) in clear.iter().filter(|(clearance, _)| *clearance <= last) {
            if settled.get(*pair).is_some_and(|fit| fit.clearance_at_least_mm.is_some()) {
                mismatch(&mut out, pair, format!("{clearance} mm is among the {} nearest, and was only bounded", exactly.nearest));
            }
        }
    }
    for [a, b] in &exactly.pairs {
        let fit = settled.get(&format!("{a}/{b}")).or_else(|| settled.get(&format!("{b}/{a}")));
        if fit.is_some_and(|fit| fit.clearance_at_least_mm.is_some()) {
            mismatch(&mut out, &format!("{a}/{b}"), "a check reads this pair, and it was only bounded".into());
        }
    }
    if carried {
        let first = parcad_occt::Options { pairs: parcad_occt::Pairs::Within(0), ..opts() };
        let mut held = match parcad_occt::evaluate(doc, &first) {
            Ok(s) => s,
            Err(e) => return failed(format!("the bounded evaluate that starts no pair: {e}")),
        };
        for within in [Some(std::time::Duration::ZERO), None] {
            match parcad_occt::fit_pairs(doc, within, held.pairs_held(), &opts()) {
                Ok(fitted) => held = held.with_pairs_fitted(fitted),
                Err(e) => return failed(format!("carrying the bounded pairs over: {e}")),
            }
        }
        let as_json = |between: &[parcad_occt::BodyFit]| serde_json::to_value(between).expect("pairs serialise");
        if held.pairs_left != 0 || as_json(&held.between) != as_json(&bounded.between) {
            out.extend(failed(format!(
                "carried over three requests, {} pairs settled and {} left, otherwise than the one evaluate's",
                held.between.len(),
                held.pairs_left
            )));
        }
    }
    out
}

/// The body pairs measured as a server out of kernel time measures them,
/// each request on a worker that holds nothing: an evaluate that starts no
/// pair, a request that starts one, and one for the rest told which the host
/// holds, merged as the host merges them. What differs from `plain`, the one
/// evaluate's pairs, or from that sequence, is returned.
pub fn carried_pairs(doc: &Doc, timeout: std::time::Duration, plain: &BTreeMap<String, BetweenExpect>, tol: &Tolerance) -> Vec<Mismatch> {
    let failed = |detail: String| vec![Mismatch { field: "pairs_carried_over".into(), detail }];
    let opts = || parcad_occt::Options { timeout, uncached: true, ..Default::default() };
    let first = parcad_occt::Options { pairs: parcad_occt::Pairs::Within(0), ..opts() };
    let mut carried = match parcad_occt::evaluate(doc, &first) {
        Ok(s) => s,
        Err(e) => return failed(format!("the evaluate that starts no pair: {e}")),
    };
    if (carried.between.len(), carried.pairs_left) != (0, plain.len()) {
        return failed(format!(
            "an evaluate past its pair deadline held {} pairs and left {}, where it should hold none and leave {}",
            carried.between.len(),
            carried.pairs_left,
            plain.len()
        ));
    }
    for (within, held) in [(Some(std::time::Duration::ZERO), 1), (None, plain.len())] {
        match parcad_occt::fit_pairs(doc, within, carried.pairs_held(), &opts()) {
            Ok(fitted) => carried = carried.with_pairs_fitted(fitted),
            Err(e) => return failed(format!("carrying the pairs over: {e}")),
        }
        if carried.between.len() != held || carried.pairs_left != plain.len() - held {
            return failed(format!(
                "after a request {}, the host held {} pairs with {} left, where it should hold {held}",
                if within.is_some() { "that starts one pair" } else { "for the rest" },
                carried.between.len(),
                carried.pairs_left
            ));
        }
    }
    check_pairs("pairs_carried_over", plain, &pairs_of(&carried.between, &carried.loosest), tol)
}

/// The part's own checks, judged exactly as the app's reply judges them: off
/// the snapshot the same measure code builds, with a `wall` check's sweep
/// asked of the worker that has just built the part.
fn judge_checks(doc: &Doc, s: &parcad_occt::Success, timeout: std::time::Duration) -> Result<Option<ChecksExpect>, String> {
    if doc.checks.is_empty() {
        return Ok(None);
    }
    let evaluated = parcad_evaluation::evaluated(doc, s, 0, false)?;
    let mut sweep = |min: f64| {
        let spec = parcad_occt::Perceive {
            thickness: Some(parcad_occt::ThicknessSpec { max_samples: 6000, threshold_mm: Some(min) }),
            ..Default::default()
        };
        let opts = parcad_occt::Options { timeout, ..Default::default() };
        parcad_occt::perceive(doc, &spec, &opts)
            .map_err(|e| e.to_string())?
            .thickness
            .ok_or_else(|| "the kernel measured no thickness for the wall check".to_string())
    };
    let mut holes = || {
        let spec = parcad_occt::Perceive { holes: true, ..Default::default() };
        let opts = parcad_occt::Options { timeout, ..Default::default() };
        Ok(parcad_occt::perceive(doc, &spec, &opts).map_err(|e| e.to_string())?.holes)
    };
    let mut moving = |specs: &[parcad_occt::protocol::MotionSpec], mechanisms: &[parcad_occt::protocol::MechanismSpec]| {
        let spec = parcad_occt::Perceive { motions: specs.to_vec(), mechanism: mechanisms.to_vec(), ..Default::default() };
        let opts = parcad_occt::Options { timeout, ..Default::default() };
        let moved = parcad_occt::perceive(doc, &spec, &opts).map_err(|e| e.to_string())?;
        Ok(parcad_evaluation::checks::Moved::Measured { motions: moved.motions, mechanism: moved.mechanism })
    };
    let measures = parcad_evaluation::checks::Measures { wall: &mut sweep, holes: &mut holes, moving: &mut moving };
    let report = parcad_evaluation::checks::judge(doc, &evaluated.snapshot, measures)?.done()?;
    Ok(Some(ChecksExpect::from(&report)))
}

/// The verdict on a part's brief, for a part that declares one. Judged from
/// the same snapshot the app's reply carries, so a case pins what a reader
/// is told rather than a second computation of it.
fn judge_brief(doc: &Doc, s: &parcad_occt::Success) -> std::result::Result<Option<BriefExpect>, String> {
    let Some(brief) = &doc.brief else { return Ok(None) };
    let evaluated = parcad_evaluation::evaluated(doc, s, 0, false)?;
    let snapshot = &evaluated.snapshot;
    let report = parcad_evaluation::brief::judge(brief, snapshot.size, snapshot.volume_mm3, &snapshot.prints_on);
    Ok(Some(BriefExpect {
        verdict: report.verdict.clone(),
        envelope_over_mm: report.envelope.as_ref().and_then(|e| e.over_mm),
        envelope_on: report.envelope.as_ref().and_then(|e| e.on.clone()),
        budget_cm3: report.budget_cm3.as_ref().map(|b| b.measured),
    }))
}

/// Where each tag's faces sit, as the kernel reports them and the app's
/// reply carries them. Kept identical on purpose: a corpus that pins a number
/// nothing on the wire produces is pinning the wrong number.
fn locate_tags(s: &parcad_occt::Success) -> (BTreeMap<String, [f64; 6]>, Vec<String>) {
    let boxes = s
        .tag_extents
        .iter()
        .map(|e| {
            let (lo, hi) = (e.min, e.max);
            (e.tag.clone(), [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]])
        })
        .collect();
    (boxes, s.unlocated_tags.clone())
}

/// Ask the exact kernel the case's perception questions.
pub fn perceive(
    doc: &Doc,
    expect: &crate::case::PerceptionExpect,
    timeout: std::time::Duration,
) -> std::result::Result<parcad_occt::Perceived, String> {
    let spec = parcad_occt::Perceive {
        points: expect.points.iter().map(|p| p.at).collect(),
        rays: expect
            .rays
            .iter()
            .map(|r| parcad_occt::RayLine { origin: r.origin, direction: r.direction, max_distance: None })
            .collect(),
        thickness: expect.thickness.as_ref().map(|t| parcad_occt::ThicknessSpec {
            max_samples: t.max_samples.unwrap_or(6000),
            threshold_mm: t.threshold_mm,
        }),
        holes: false,
        motions: Vec::new(),
        mechanism: Vec::new(),
        motions_within: None,
    };
    let opts = parcad_occt::Options { timeout, ..Default::default() };
    parcad_occt::perceive(doc, &spec, &opts).map_err(|e| e.to_string())
}

/// Lay `reference` against the part in the isolated kernel, as `check_fit` does.
pub fn fit(
    doc: &Doc,
    reference: &Doc,
    timeout: std::time::Duration,
) -> std::result::Result<parcad_occt::FitReport, String> {
    let opts = parcad_occt::Options { timeout, ..Default::default() };
    parcad_occt::check_fit(doc, reference, &opts).map_err(|e| e.to_string())
}

/// Whether the exact backend can run at all here.
///
/// Checked once up front so that a missing worker reports as "skipped, build it
/// like this" rather than as every B-rep case failing for the same reason.
pub fn brep_available() -> std::result::Result<(), String> {
    // Built from the types rather than a JSON literal so it cannot drift out of
    // step with the schema it is meant to probe.
    let doc = Doc {
        nodes: vec![parcad_core::graph::Node {
            op: parcad_core::graph::Op::Cuboid {
                size: parcad_core::graph::V3::new(1.0, 1.0, 1.0),
            },
            tag: None,
            material: None,
            hole_cutter: None,
        }],
        root: 0,
        units: "mm".to_string(),
        requires: Vec::new(),
        brief: None,
        anchors: Vec::new(),
        checks: Vec::new(),
        mechanism: None,
        movements: Vec::new(),
    };

    match parcad_occt::evaluate(&doc, &parcad_occt::Options::default()) {
        Ok(_) => Ok(()),
        Err(parcad_occt::OcctError::Host(m)) => Err(m),
        // Anything else means the worker ran. A one-millimetre cube that gets
        // rejected is a real failure, and the cases will say so.
        Err(_) => Ok(()),
    }
}
