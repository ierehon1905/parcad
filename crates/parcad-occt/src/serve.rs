//! What the worker does with one request, apart from how the request arrived.
//!
//! The native worker reads frames from stdin and writes each reply to a file
//! (`bin/worker.rs`); ParCAD web calls [`run`] from a Web
//! Worker and hands the reply straight back. Both answer from this code.

use parcad_core::graph::Material;
use crate::backend::{self, BuildCache};
use crate::backstop::{self, Backstop};
use crate::motion;
use crate::overhang;
use crate::perceive;
use crate::protocol::{
    breadcrumb, deflection_refused, edge_curve, AnchorMeasured, BodyFit, BodyKind, BodySpan, EdgeCurve, ExactMass, Exactly, FaceRun,
    FaceSummary, FitReport, MechanismSpec, MeshFor, MotionSpec, MotionsLeft, Overhang, Pairs, PairsFitted, Request, Response,
    Success, SurfaceMeasure,
    TargetPreview, Timings, Topology, WallRange,
};
use opencascade::primitives::Shape;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The part's edges as polylines to draw: [`backend::logical_edges`], the
/// same edges selection counts. A seam, a split between faces of one surface
/// and a sphere's degenerate pole are bookkeeping, not features of the part —
/// drawing a seam puts a crack down every bore — and a curve only such a line
/// cut is drawn whole. An edge no face borders belongs to no surface drawn
/// here; one face makes it a free edge.
///
/// Each line runs through the nodes the shape's mesh put on its edge, so it
/// lies on the triangles beside it; where no face's mesh carries the edge it
/// is the exact curve's samples. Keys, length and centre come from those
/// samples either way, and each edge is returned with its key, which
/// numbers it, and the keys of the kernel edges it is drawn from, which
/// say whose treatment made it. See docs/GOTCHAS.md, "An edge drawn from
/// its own samples dashes on a curved face".
fn edge_curves(shape: &opencascade::primitives::Shape, logical: &[backend::LogicalEdge]) -> anyhow::Result<Vec<(KeyedEdge, Vec<EdgeKey>)>> {
    use std::collections::{HashMap, HashSet};

    let samples = |edge: &opencascade::primitives::Edge| -> Vec<[f32; 3]> {
        edge.approximation_segments().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect()
    };
    let mut faces_bordering: HashMap<Vec<[i64; 3]>, usize> = HashMap::new();
    let mut meshed: HashMap<Vec<[i64; 3]>, Vec<glam::DVec3>> = HashMap::new();
    for face in shape.faces() {
        let mut seen_here = HashSet::new();
        for edge in face.edges() {
            let key = edge_key(&samples(&edge));
            if !meshed.contains_key(&key) {
                if let Some(nodes) = edge.polygon_on(&face).map_err(|e| anyhow::anyhow!(e))? {
                    meshed.insert(key.clone(), nodes);
                }
            }
            if seen_here.insert(key.clone()) {
                *faces_bordering.entry(key).or_default() += 1;
            }
        }
    }

    let mut edges = Vec::new();
    for logical in logical {
        let runs: Vec<Vec<[f32; 3]>> = logical.pieces.iter().map(samples).collect();
        let keys: Vec<Vec<[i64; 3]>> = runs.iter().map(|run| edge_key(run)).collect();
        let faces: Vec<usize> = keys.iter().map(|key| faces_bordering.get(key).copied().unwrap_or(0)).collect();
        if faces.contains(&0) {
            continue;
        }
        let exact: Vec<[f32; 3]> = match &logical.points {
            Some(joined) => joined.iter().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect(),
            None => runs.into_iter().next().unwrap_or_default(),
        };
        let drawn = keys
            .iter()
            .map(|key| meshed.get(key).cloned())
            .collect::<Option<Vec<_>>>()
            .and_then(backend::joined_end_to_end)
            .filter(|nodes| nodes.len() >= 2);
        let order = edge_key(&exact);
        let Some(mut curve) = edge_curve(exact) else {
            continue;
        };
        if curve.length_mm <= 1e-6 {
            continue;
        }
        if let Some(nodes) = drawn {
            curve.points = nodes.iter().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect();
        }
        curve.free = faces.iter().all(|&count| count == 1);
        curve.tangent = logical.tangent;
        edges.push(((order, curve), keys));
    }
    Ok(edges)
}

/// A curve as [`edge_key`] writes it.
type EdgeKey = Vec<[i64; 3]>;

/// An edge and the [`edge_key`] of its exact curve's samples.
type KeyedEdge = (EdgeKey, EdgeCurve);

/// Same stable key used to deduplicate an edge, independent of its curve
/// direction. The visible ID is intentionally stable within one result only.
fn edge_key(points: &[[f32; 3]]) -> Vec<[i64; 3]> {
    let forward: Vec<[i64; 3]> = points
        .iter()
        .map(|p| {
            [
                (p[0] as f64 * 1000.0).round() as i64,
                (p[1] as f64 * 1000.0).round() as i64,
                (p[2] as f64 * 1000.0).round() as i64,
            ]
        })
        .collect();
    let backward: Vec<[i64; 3]> = forward.iter().rev().copied().collect();
    forward.min(backward)
}

/// Read a foreign STEP export and reply with its measured geometry.
///
/// Runs here, not in the host, because OCCT's STEP reader is OCCT code on
/// input nobody vetted — the same argument that puts evaluation in this
/// process. Every number is measured off the file's B-rep after transfer.
fn probe_step(path: &std::path::Path) -> Response {
    use crate::protocol::{CurveProbe, StepProbe};

    breadcrumb("reading a STEP file");
    if !path.exists() {
        return Response::Error {
            stage: "reading a STEP file".into(),
            message: format!(
                "no file at {} — give the absolute path of a .step export",
                path.display()
            ),
        };
    }
    let shape = match opencascade::primitives::Shape::read_step(path) {
        Ok(shape) => shape,
        Err(e) => {
            return Response::Error {
                stage: "reading a STEP file".into(),
                message: format!(
                    "OpenCASCADE cannot read {} as STEP ({e}). The file must be a \
                     STEP (.step / .stp) export; an STL or a native CAD document \
                     is not one, whatever its extension says",
                    path.display()
                ),
            }
        }
    };

    breadcrumb("measuring the STEP");
    let json = shape.geometry_json();
    let mut probe: StepProbe = match serde_json::from_str(&json) {
        Ok(probe) => probe,
        Err(e) => {
            return Response::Error {
                stage: "measuring the STEP".into(),
                message: format!(
                    "the kernel's geometry report does not match the protocol \
                     schema ({e}) — the vendored Shape_geometry_json and \
                     protocol.rs have drifted apart and must be changed together"
                ),
            }
        }
    };

    // Derived views of the measured data: the tally a recreation compares
    // against a Fusion measurement dump, and the ready-to-use polygon for a
    // loop that is all straight lines.
    for solid in &mut probe.solids {
        for face in &solid.faces {
            *solid
                .face_types
                .entry(face.surface.kind().to_string())
                .or_insert(0) += 1;
        }
    }
    for solid in &mut probe.solids {
        for face in &mut solid.faces {
            for wire in &mut face.wires {
                if wire
                    .edges
                    .iter()
                    .all(|edge| matches!(edge, CurveProbe::Line { .. }))
                    && !wire.edges.is_empty()
                {
                    wire.polygon = Some(
                        wire.edges
                            .iter()
                            .map(|edge| edge.endpoints().0)
                            .collect(),
                    );
                }
            }
        }
    }

    breadcrumb("done");
    Response::StepProbe(Box::new(probe))
}

/// How fine a request wants each body's mesh: `shown`, or what `mesh_for`
/// makes of it for that body's size.
#[derive(Clone, Copy)]
struct Fineness {
    shown: f64,
    mesh_for: MeshFor,
}

impl Fineness {
    fn of(request: &Request) -> Self {
        Self { shown: request.deflection, mesh_for: request.mesh_for }
    }

    /// The deflection `shape` is meshed at. Planes, cylinders, cones, spheres
    /// and tori mesh in milliseconds at the shown deflection, and a coarser
    /// mesh of them only moves the size read off it; the box is read for an
    /// overview mesh of a free-form body alone.
    fn for_shape(self, shape: &Shape) -> f64 {
        match self.mesh_for {
            MeshFor::Showing => self.shown,
            MeshFor::Overview if shape.is_analytic() => self.shown,
            MeshFor::Overview => self.mesh_for.deflection(self.shown, perceive::rough_diagonal(shape)),
        }
    }
}

/// How far a face's triangles may cover less or more of its parameter plane
/// than its mesh boundary encloses, as a share of that: rounding only.
const UV_COVER_TOLERANCE: f64 = 1e-6;

/// Signed enclosed volume and surface area of a triangle mesh, in mm³ and mm².
fn volume_and_area(mesh: &opencascade::mesh::Mesh) -> (f64, f64) {
    let (mut volume, mut area) = (0.0, 0.0);
    for t in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (
            mesh.vertices[t[0]],
            mesh.vertices[t[1]],
            mesh.vertices[t[2]],
        );
        volume += a.dot(b.cross(c)) / 6.0;
        area += (b - a).cross(c - a).length() / 2.0;
    }
    (volume, area)
}

pub fn run(request: Request, cache: &mut BuildCache) -> Response {
    if request.uncached {
        return run(Request { uncached: false, ..request }, &mut BuildCache::default());
    }
    let arrived = Instant::now();
    breadcrumb("reading the request");
    if let Some(path) = &request.probe_step {
        return probe_step(path);
    }

    let Some(doc) = request.doc.clone() else {
        return Response::Error {
            stage: "reading the request".into(),
            message: "the request carries no document and no probe; nothing to do".into(),
        };
    };
    if let Some(message) = deflection_refused(request.deflection) {
        return Response::Error { stage: "reading the request".into(), message };
    }
    let fineness = Fineness::of(&request);
    if let Some(reference) = request.fit_against {
        breadcrumb("checking the fit");
        return match backend::with_reuse(cache, &doc, || backend::check_fit(&doc, &reference)) {
            Ok(report) => Response::Fit(Box::new(report)),
            Err(e) => Response::Error {
                stage: "checking the fit".into(),
                message: format!("{e:#}"),
            },
        };
    }
    if let Some(node) = request.inspect_target {
        breadcrumb(&format!("resolving target for node {node}"));
        return match backend::with_reuse(cache, &doc, || backend::inspect_edge_target(&doc, node)) {
            Ok(target) => Response::TargetPreview(TargetPreview {
                node,
                edges: target.edges,
                vertices: target.vertices,
                edge_count: target.edge_count,
                vertex_count: target.vertex_count,
                provenance: target.provenance,
            }),
            Err(e) => Response::Error {
                stage: "resolving selected-edge target".into(),
                message: format!("{e:#}"),
            },
        };
    }

    breadcrumb("lowering the graph");
    let t0 = Instant::now();
    let (part, measured) =
        backend::measuring_fits(|| backend::with_reuse(cache, &doc, || backend::build_part(&doc)));
    let part = match part {
        Ok(part) => part,
        Err(e) => {
            return Response::Error {
                stage: "lowering the graph".into(),
                message: format!("{e:#}"),
            }
        }
    };
    let shape = &part.shape;
    let build_ms = t0.elapsed().as_millis() as u64;

    if let Some(ask) = &request.fit_pairs {
        // A worker that did not build the part has not meshed it either, and
        // a fit reads the mesh where there is one: measured as an evaluate would.
        for ((body, names), key) in part.bodies.iter().zip(&part.names).zip(&part.keys) {
            if cache.measures.kept_as(Some(&body.name), &body.shape, key).is_none() {
                let who = format!("body `{}`: ", body.name);
                let body = perceive::Body::new(Some(&body.name), &body.shape, names);
                if let Err(refusal) = cache.measures.measure(&body, key, &who, false, fineness) {
                    return refusal;
                }
            }
        }
        let reach = ask.within_ms.map_or(Reach::All, |ms| Reach::Until(arrived + Duration::from_millis(ms)));
        return match body_pairs(&part, &doc, &mut cache.measures, reach, &ask.known, ask.exactly.as_ref()) {
            Ok((between, left)) => Response::Pairs(Box::new(PairsFitted { between, left })),
            Err(refusal) => refusal,
        };
    }

    if let Some(spec) = &request.perceive {
        breadcrumb("checking which way the solid faces");
        let finished: Vec<(String, &opencascade::primitives::Shape)> = if part.bodies.is_empty() {
            vec![("part".to_string(), shape)]
        } else {
            part.bodies.iter().map(|body| (format!("body `{}`", body.name), &body.shape)).collect()
        };
        for (who, body) in finished {
            if let Err(e) = backend::check_finished(body, &who) {
                return Response::Error {
                    stage: "measuring the solid".into(),
                    message: format!("{e:#}"),
                };
            }
        }
        breadcrumb("measuring the solid");
        let mut bodies = perceive::bodies_of(&part);
        let references = part.bodies.iter().map(|body| body.reference).chain(std::iter::repeat(false));
        let keys = part.keys.iter().zip(references).filter(|(_, reference)| !reference);
        for (body, (key, _)) in bodies.iter_mut().zip(keys) {
            cache.measures.lend(body, key);
        }
        let answer = perceive::perceive(&bodies, spec).and_then(|mut answer| {
            if !spec.motions.is_empty() || spec.mechanism.is_some() {
                breadcrumb("moving the bodies through their ranges");
                let within = spec.motions_within.map(|within| motion::Within::of(arrived, within));
                match cache.measures.motions(&part, &backend::resolve_motion_specs(&doc, &spec.motions)?, spec.mechanism.as_ref(), within)? {
                    (motion::Folded::Measured(motions, mechanism), _) => (answer.motions, answer.mechanism) = (motions, mechanism),
                    (motion::Folded::Waiting { swept, of }, finished) => {
                        answer.motions_left = Some(MotionsLeft { swept, of, stalled: !finished });
                    }
                }
            }
            Ok(answer)
        });
        return match answer {
            Ok(answer) => Response::Perceived(Box::new(answer)),
            Err(e) => Response::Error {
                stage: "measuring the solid".into(),
                message: format!("{e:#}"),
            },
        };
    }

    let t1 = Instant::now();
    breadcrumb("naming the faces");
    // Every body, references included, is measured and drawn; `bodies_of`
    // is the part alone, which is what the probes and the tags read.
    let every_body: Vec<perceive::Body> = if part.bodies.is_empty() {
        perceive::bodies_of(&part)
    } else {
        part.bodies
            .iter()
            .zip(&part.names)
            .map(|(body, names)| perceive::Body::new(Some(&body.name), &body.shape, names))
            .collect()
    };
    let bodies = perceive::bodies_of(&part);
    let materials = doc.body_materials();
    let references = doc.reference_bodies();
    let mut whole = Assembled::default();
    let mut overhangs = Vec::new();
    let mut uneven_finish = Vec::new();
    let mut openings = Vec::new();
    let mut unmirrored = Vec::new();
    let mut edge_finish = crate::protocol::EdgeFinish::default();
    for ((body, material), key) in every_body.iter().zip(materials).zip(&part.keys) {
        let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
        let reference = body.name.is_some_and(|name| references.contains(&name));
        match cache.measures.measure(body, key, &who, !request.drawing, fineness) {
            Ok(measured) => {
                let mut measured = measured.named(body, &part.treatment_owners);
                for face in &mut measured.faces {
                    face.material = if reference { Some(Material::reference()) } else { material.cloned() };
                }
                // A reference body is never printed, nor is one made another way
                // or bought; a surface has nothing to hold up. Each body in the
                // orientation it declared, or as drawn.
                let printed = body.name.is_none_or(|name| {
                    doc.bodies().and_then(|named| named.iter().find(|n| n.name == name)).is_none_or(|n| n.printed())
                });
                if !request.drawing && !reference && printed && measured.kind == BodyKind::Solid {
                    breadcrumb(&format!("{who}measuring overhang as it prints"));
                    let declared = doc
                        .bodies()
                        .and_then(|named| named.iter().find(|n| Some(n.name.as_str()) == body.name))
                        .and_then(|n| n.printed_up);
                    let up = declared.map_or(glam::DVec3::Z, |u| glam::DVec3::new(u.x, u.y, u.z));
                    let threshold = parcad_core::brief::OverhangAngle::of(doc.brief.as_ref()).deg;
                    let mut found = cache.measures.overhang(body, key, &measured, up, declared.is_some(), threshold);
                    // Kept per body, numbered from its own first face.
                    for face in &mut found.down_faces {
                        *face += whole.numbered_faces as u32;
                    }
                    overhangs.push(found);
                }
                // The author's own bodies, each against every other, references
                // too: a bought part's edges are its maker's, and a seam is one
                // whatever it runs along.
                let bought = body.name.is_some_and(|name| {
                    doc.bodies().and_then(|named| named.iter().find(|n| n.name == name)).is_some_and(|n| n.bought.is_some())
                });
                if !request.drawing && !reference && !bought && measured.kind == BodyKind::Solid {
                    breadcrumb(&format!("{who}reading the edge finish"));
                    let others: Vec<&Shape> =
                        part.bodies.iter().filter(|other| Some(other.name.as_str()) != body.name).map(|other| &other.shape).collect();
                    let census = crate::finish::census(body, &measured.faces, &measured.logical, &doc, &others);
                    uneven_finish.extend(census.uneven);
                    edge_finish += census.finish;
                    let mut pairs = crate::mirror::unmirrored(body.name, &measured.faces, whole.numbered_faces);
                    // Rims are read only for a body with a pair to name.
                    if !pairs.is_empty() {
                        let rims: Vec<_> = crate::backend::hole_rims(body.shape)
                            .unwrap_or_default()
                            .iter()
                            .map(|rim| (rim.centre.to_array(), rim.axis.to_array(), rim.radius))
                            .collect();
                        for pair in &mut pairs {
                            pair.holes = crate::mirror::bored(pair, &rims);
                        }
                    }
                    unmirrored.extend(pairs);
                }
                // A bought body's too: a `holes` check counts the holes of every body but a reference.
                if !request.drawing && !reference && measured.kind == BodyKind::Solid {
                    breadcrumb(&format!("{who}measuring its openings"));
                    openings.extend(crate::openings::openings(body, &measured.faces, whole.numbered_faces));
                }
                whole.append(body.name, reference, measured)
            }
            Err(refusal) => return named_by_node(refusal, &doc, body, fineness, cache),
        }
    }
    let mesh_ms = t1.elapsed().as_millis() as u64;
    breadcrumb("finding what stands in the openings");
    crate::openings::note_what_stands_in(&mut openings, &every_body, &doc);
    let (measured_anchors, anchors_unmeasured) = backend::anchors_to_measure(&doc, &part);
    let anchors: Vec<AnchorMeasured> = if request.drawing {
        Vec::new()
    } else {
        breadcrumb("measuring the anchors");
        measured_anchors
            .into_iter()
            .filter_map(|anchor| {
                let body = every_body.iter().find(|b| b.name == anchor.body.as_deref())?;
                let origin = glam::DVec3::new(anchor.origin.x, anchor.origin.y, anchor.origin.z);
                let z = glam::DVec3::new(anchor.z.x, anchor.z.y, anchor.z.z);
                let signed_mm = perceive::off_surface(body, origin);
                Some(AnchorMeasured {
                    name: anchor.name.clone(),
                    body: anchor.body.clone(),
                    origin: origin.to_array(),
                    z: z.to_array(),
                    signed_mm,
                    z_out: (signed_mm == 0.0).then(|| perceive::z_leaves(body, origin, z)).flatten(),
                })
            })
            .collect()
    };
    let (tag_extents, unlocated_tags) = if request.drawing {
        Default::default()
    } else {
        breadcrumb("locating the tags");
        perceive::tag_extents(&part, &bodies)
    };

    let reach = match request.pairs {
        _ if request.drawing => Reach::Held,
        Pairs::Every => Reach::All,
        Pairs::Held => Reach::Held,
        Pairs::Within(ms) => Reach::Before(arrived + Duration::from_millis(ms)),
    };
    // A drawing is wanted at once, and bounds are for a reply that measures.
    let exactly = if request.drawing { None } else { request.exactly.as_ref() };
    let (between, pairs_left) = match body_pairs(&part, &doc, &mut cache.measures, reach, &[], exactly) {
        Ok(pairs) => pairs,
        Err(refusal) => return refusal,
    };

    let joints = if request.drawing { Vec::new() } else { cache.measures.joints.measured(&part, &doc) };

    let t2 = Instant::now();
    let mut step_path = None;
    if let Some(path) = &request.step_path {
        breadcrumb("writing STEP");
        match shape.write_step(path) {
            Ok(()) => step_path = Some(path.clone()),
            Err(e) => {
                return Response::Error {
                    stage: "writing STEP".into(),
                    message: format!("cannot write {}: {e}", path.display()),
                }
            }
        }
    }

    let mut stl_path = None;
    if let Some(path) = &request.stl_path {
        if !whole.kinds.iter().all(BodyKind::is_solid) {
            return Response::Error {
                stage: "writing STL".into(),
                message: "the part has a surface body, and STL describes closed solids: a surface has no \
                          inside for a slicer to fill. Thicken it first — .thicken(t) — or export STEP, \
                          which carries surfaces exactly"
                    .into(),
            };
        }
        breadcrumb("writing STL");
        // At a shown mesh's tolerance, so this writes the triangulation already
        // on a shape drawn for showing; the binding's old 0.001 mm re-meshed every
        // face, and spent the whole 20 s budget on eighteen filleted bosses.
        match shape.write_stl(path, request.deflection) {
            Ok(()) => stl_path = Some(path.clone()),
            Err(e) => {
                return Response::Error {
                    stage: "writing STL".into(),
                    message: format!("cannot write {}: {e}", path.display()),
                }
            }
        }
    }
    let export_ms = t2.elapsed().as_millis() as u64;

    breadcrumb("done");
    let Assembled {
        positions,
        normals,
        indices,
        face_runs,
        faces,
        mut edges,
        topology,
        numbered_faces: _,
        bodies,
        kinds,
        surfaces,
        masses,
        deflection_mm,
    } = whole;
    // One numbering across every body, in the same key order a one-solid
    // part's edges have always had.
    edges.sort_by(|a, b| a.0.cmp(&b.0));
    let edges: Vec<EdgeCurve> = edges
        .into_iter()
        .enumerate()
        .map(|(index, (_, mut edge))| {
            edge.id = format!("edge@{index}");
            edge
        })
        .collect();
    Response::Ok(Box::new(Success {
        collisions: part.collisions.clone(),
        overhang: overhangs,
        positions,
        normals,
        indices,
        face_runs,
        faces,
        edges,
        deflection_mm: if deflection_mm > 0.0 { deflection_mm } else { request.deflection },
        deviation_mm: measured.deviation_mm,
        loft_wall_mm: measured.loft_wall_mm.map(|[min, max]| WallRange { min, max }),
        facet_sag_mm: measured.facet_sag_mm,
        thickened_mm: measured.thickened_mm.map(|[min, max]| WallRange { min, max }),
        offset_mm: measured.offset_mm.map(|[min, max]| WallRange { min, max }),
        patch_gap_mm: measured.patch_gap_mm,
        curvature_jump_per_mm: measured.curvature_jump_per_mm,
        kind: if kinds.iter().all(BodyKind::is_solid) { BodyKind::Solid } else { BodyKind::Surface },
        surfaces,
        topology,
        bodies,
        between,
        pairs_left,
        drawing: request.drawing,
        tag_extents,
        unlocated_tags,
        treatment_edges: part.treatment_edges.values().cloned().collect(),
        uneven_finish,
        openings,
        unmirrored,
        joints,
        anchors,
        anchors_unmeasured: if request.drawing { 0 } else { anchors_unmeasured },
        edge_finish,
        mass: masses.into_iter().collect::<Option<Vec<_>>>().and_then(|all| ExactMass::combined(&all)),
        timings: Timings {
            build_ms,
            mesh_ms,
            export_ms,
        },
        step_path,
        stl_path,
    }))
}

/// How far into the body pairs the measure cache does not hold a reply goes.
#[derive(Clone, Copy)]
enum Reach {
    All,
    Held,
    /// Starts no pair after this instant.
    Before(Instant),
    /// Starts no pair after this instant but the first.
    Until(Instant),
}

impl Reach {
    /// Whether another pair is started, `fitted` having been already.
    fn starts(self, fitted: usize) -> bool {
        match self {
            Reach::All => true,
            Reach::Held => false,
            Reach::Before(deadline) => Instant::now() < deadline,
            // At least one, so a slice shorter than any pair still gets through them.
            Reach::Until(deadline) => fitted == 0 || Instant::now() < deadline,
        }
    }
}

/// The part's settled body pairs in the order a reply lists them, and how
/// many are not settled yet. A pair is settled once measured, or bounded
/// where `exactly` wants no figure for it; absent, every pair is measured.
/// `reach` says how far into the rest this request measures, nearest bound
/// first. The `known` pairs are none of these, unless `exactly` wants one
/// of their bounds measured.
fn body_pairs(
    part: &backend::BuiltPart,
    doc: &parcad_core::graph::Doc,
    measures: &mut MeasureCache,
    reach: Reach,
    known: &[BodyFit],
    exactly: Option<&Exactly>,
) -> Result<(Vec<BodyFit>, usize), Response> {
    let bodies: Vec<_> = part.bodies.iter().zip(&part.keys).collect();
    let mut outlines = Vec::new();
    if exactly.is_some() {
        for (body, key) in &bodies {
            breadcrumb(&format!("bounding body {}", body.name));
            let outline = measures.outline(&body.name, &body.shape, key).map_err(|e| Response::Error {
                stage: format!("bounding body {}", body.name),
                message: format!("{e:#}"),
            })?;
            outlines.push(outline);
        }
    }
    let pairs: Vec<(usize, usize)> = (0..bodies.len()).flat_map(|i| (i + 1..bodies.len()).map(move |j| (i, j))).collect();
    let shapes = |i: usize| (&bodies[i].0.shape, bodies[i].1);
    let measured = |a: &str, b: &str, (fit, seat): Fitted| BodyFit {
        press_fit: seat.map(|seat| seat.named(a, b)),
        ..BodyFit::measured(a, b, fit)
    };
    let mut fits = Vec::with_capacity(pairs.len());
    let mut held = Vec::with_capacity(pairs.len());
    for &(i, j) in &pairs {
        let (a, b) = (&bodies[i].0.name, &bodies[j].0.name);
        let host_holds = known.iter().find(|fit| fit.a == *a && fit.b == *b);
        held.push(host_holds.is_some());
        fits.push(match host_holds {
            Some(fit) => fit.clone(),
            None => match measures.held(shapes(i), shapes(j)) {
                Some(fit) => measured(a, b, fit),
                None if outlines.is_empty() => BodyFit::bounded(a, b, 0.0),
                None => BodyFit::bounded(a, b, measures.bound(shapes(i), shapes(j), (&outlines[i], &outlines[j]))),
            },
        });
    }

    let every = Exactly::every();
    let exactly = exactly.unwrap_or(&every);
    let reference = |name: &str| part.bodies.iter().any(|body| body.reference && body.name == name);
    let mut fresh = vec![false; fits.len()];
    let mut fitted = 0;
    while let Some(k) = exactly.next(&fits, &reference) {
        if !reach.starts(fitted) {
            break;
        }
        fitted += 1;
        let (i, j) = pairs[k];
        let (a, b) = (&bodies[i].0.name, &bodies[j].0.name);
        breadcrumb(&format!("measuring body {a} against body {b}"));
        let apart = fits[k].clearance_at_least_mm.is_some_and(|bound| bound > 0.0);
        let fit = measures.fit(shapes(i), shapes(j), apart).map_err(|e| Response::Error {
            stage: format!("measuring body {a} against body {b}"),
            message: format!("{e:#}"),
        })?;
        fits[k] = measured(a, b, fit);
        fresh[k] = true;
    }
    // Read from this document each time: a pair the caller holds was measured under another's.
    for seat in fits.iter_mut().filter_map(|fit| fit.press_fit.as_mut()) {
        let prints = doc.bodies().and_then(|named| named.iter().find(|n| n.name == seat.hole)).filter(|n| n.printed());
        seat.axis_along_print = prints.map(|n| {
            let up = n.up();
            seat.runs_along([up.x, up.y, up.z])
        });
    }

    let wanted = exactly.wanted(&fits, &reference);
    let left = wanted.iter().filter(|wanted| **wanted).count();
    let between = fits
        .into_iter()
        .enumerate()
        .filter(|&(k, _)| !wanted[k] && (!held[k] || fresh[k]))
        .map(|(_, fit)| fit)
        .collect();
    Ok((between, left))
}

/// One shape meshed, checked and described: a one-solid part, or one named
/// body of several.
#[derive(Clone)]
struct Measured {
    mesh: opencascade::mesh::Mesh,
    /// What the mesher was held to, mm: the furthest a triangle may sit from
    /// the surface. Finer where a face already carried a finer mesh.
    deflection_mm: f64,
    /// Without tags, makers or a material: all three are the request's to say.
    faces: Vec<FaceSummary>,
    /// Unowned: which treatment made an edge is read from the part built.
    edges: Vec<KeyedEdge>,
    /// The kernel edges each of `edges` is drawn from, as their owners are keyed.
    edge_pieces: Vec<Vec<EdgeKey>>,
    /// The shape's edges as a person counts them, which `edges` was drawn
    /// from and the finish census reads again.
    logical: Rc<Vec<backend::LogicalEdge>>,
    topology: Topology,
    kind: BodyKind,
    surface: Option<SurfaceMeasure>,
    mass: Option<ExactMass>,
    /// Whether [`finish`] has run: the mesh checked against the solid, and
    /// the exact volume and area integrated.
    finished: bool,
}

/// The total length of the mesh's own open edges — those one triangle
/// borders — after welding.
fn mesh_boundary_length(stats_mesh: &parcad_core::mesh::Tessellation) -> f64 {
    let mut uses: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
    for t in &stats_mesh.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *uses.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    uses.into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|((a, b), _)| {
            let (p, q) = (stats_mesh.vertices[a], stats_mesh.vertices[b]);
            let d = [(p[0] - q[0]) as f64, (p[1] - q[1]) as f64, (p[2] - q[2]) as f64];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .sum()
}

/// How many times finer a mesh that does not close is made, one try after another.
const FINER_WHEN_OPEN: [f64; 2] = [2.0, 5.0];

/// Which mesh backstop refuses `shape` at `deflection`, matching [`draw`], without touching a cached shape's mesh.
fn mesh_defect(shape: &Shape, deflection: f64) -> Option<Backstop> {
    let copy = matches!(backend::kind_of(shape), Ok(backend::Kind::Solid)).then(|| shape.bare_copy().ok()).flatten()?;
    let mut last = triangulated(&copy, deflection).ok()?.1.open_and_touching();
    if last.0 == 0 && last.1.is_empty() { return None; }
    if shape.check_validity(false).is_err() { return Some(Backstop::Broken); }
    for finer in FINER_WHEN_OPEN.map(|times| deflection / times) {
        copy.clear_mesh();
        last = triangulated(&copy, finer).ok()?.1.open_and_touching();
        if last.0 == 0 && last.1.is_empty() { return None; }
    }
    Some(if last.0 == 0 { Backstop::Touching } else { Backstop::Open })
}

/// A refused body, its refusal naming the operation whose result first fails the same way.
fn named_by_node(refusal: Response, doc: &parcad_core::graph::Doc, body: &perceive::Body, fineness: Fineness, cache: &mut BuildCache) -> Response {
    let Response::Error { stage, message } = refusal else { return refusal };
    let backstop = Backstop::named_in(&message);
    let deflection = matches!(backstop, Some(Backstop::Open | Backstop::Touching)).then(|| fineness.for_shape(body.shape));
    let invalid = |shape: &Shape| shape.check_validity(false).is_err();
    let defective = |shape: &Shape| deflection.is_some_and(|d| mesh_defect(shape, d) == backstop);
    let fails: &dyn Fn(&Shape) -> bool = match backstop {
        Some(Backstop::Broken) => &invalid,
        Some(Backstop::Open | Backstop::Touching) => &defective,
        _ => return Response::Error { stage, message },
    };
    breadcrumb("finding the operation that made it");
    let named = body.name.and_then(|name| doc.bodies()?.iter().find(|named| named.name == name)).map(|named| named.child);
    let node = backend::with_reuse(cache, doc, || backend::node_that_broke(doc, named.unwrap_or(doc.root), fails));
    let message = node.map_or(message.clone(), |(node, label)| backstop::made_at(&message, node, &label));
    Response::Error { stage, message }
}

/// The shape's triangles, as the mesher left them and welded.
fn triangulated(shape: &Shape, deflection: f64) -> Result<(opencascade::mesh::Mesh, parcad_core::mesh::Tessellation), String> {
    let mesh = shape.mesh_with(&opencascade::mesh::MeshSettings { deflection, ..Default::default() })?;
    let welded = parcad_core::mesh::Tessellation {
        vertices: mesh.vertices.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect(),
        triangles: mesh.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        resolution_mm: deflection,
    }
    .welded();
    Ok((mesh, welded))
}

/// Mesh a shape and refuse it if the mesh is not the solid. `who` names the
/// body in a refusal and is empty for a one-solid part, whose refusals read
/// exactly as they always have.
/// One body meshed at `deflection` and described, as far as drawing it needs.
fn draw(body: &perceive::Body, who: &str, deflection: f64) -> Result<Measured, Response> {
    let shape = body.shape;
    breadcrumb("counting topology");
    let topology = Topology {
        faces: shape.faces().count(),
        edges: shape.edges().count(),
    };
    if topology.faces == 0 {
        return Err(Response::Error {
            stage: "lowering the graph".into(),
            message: format!(
                "{who}the result has no faces — the operations cancelled all the material away"
            ),
        });
    }

    let kind = match backend::kind_of(shape) {
        Ok(backend::Kind::Solid) => BodyKind::Solid,
        Ok(backend::Kind::Surface) => BodyKind::Surface,
        Ok(backend::Kind::Mixed) => {
            return Err(Response::Error {
                stage: "lowering the graph".into(),
                message: format!(
                    "{who}the result is a solid with loose surface faces beside it, and a body is one \
                     or the other. Return the surface as its own body — return {{ solid, sheet }} — \
                     or thicken it and union the two"
                ),
            })
        }
        Err(e) => {
            return Err(Response::Error { stage: "counting topology".into(), message: format!("{who}{e:#}") })
        }
    };

    breadcrumb(&format!("tessellating at {deflection} mm"));
    let failed = |e: String| Response::Error { stage: "tessellating".into(), message: format!("{who}{e}") };
    let (mut mesh, mut welded) = triangulated(shape, deflection).map_err(failed)?;
    let (mut stats, mut inward) = welded.stats_and_inward_shells();
    let mut deflection = deflection;
    // The solid may be sound and its mesh not: docs/GOTCHAS.md, "A mesh refused on a sound solid".
    if kind == BodyKind::Solid && !stats.watertight {
        if let Err(report) = shape.check_validity(false) {
            let fault = report.lines().next().unwrap_or("the solid");
            return Err(failed(backstop::broken("", fault, stats.non_manifold_edges)));
        }
        let mut last = welded.open_and_touching();
        for finer in FINER_WHEN_OPEN.map(|times| deflection / times) {
            breadcrumb(&format!("tessellating from nothing at {finer} mm (the mesh did not close)"));
            shape.clear_mesh();
            let (again, again_welded) = triangulated(shape, finer).map_err(failed)?;
            last = again_welded.open_and_touching();
            if last.0 == 0 && last.1.is_empty() {
                let (again_stats, again_inward) = again_welded.stats_and_inward_shells();
                (mesh, welded, stats, inward, deflection) = (again, again_welded, again_stats, again_inward, finer);
                break;
            }
        }
        if !stats.watertight {
            return Err(Response::Error {
                stage: "tessellating".into(),
                message: match last {
                    (0, touching) if !touching.is_empty() => backstop::touching(who, &touching),
                    _ => backstop::open(who, stats.non_manifold_edges, stats.triangles * 3),
                },
            });
        }
    }
    let logical = match backend::logical_edges(shape) {
        Ok(logical) => Rc::new(logical),
        Err(e) => return Err(Response::Error { stage: "tessellating".into(), message: format!("{who}{e:#}") }),
    };
    let (edges, edge_pieces) = match edge_curves(shape, &logical) {
        Ok(edges) => edges.into_iter().unzip(),
        Err(e) => return Err(Response::Error { stage: "tessellating".into(), message: format!("{who}{e:#}") }),
    };
    // The backstops, behind whatever the construction sites caught. A shape whose
    // triangles do not close is not a solid, whatever `IsDone()` said, and this
    // check does not depend on understanding why OCCT produced one — which
    // matters, because that list is only as complete as the bugs already met.
    let surface = if kind == BodyKind::Surface {
        let census = match shape.census() {
            Ok(census) => census,
            Err(e) => return Err(Response::Error { stage: "counting topology".into(), message: format!("{who}{e}") }),
        };
        // A surface's mesh is open exactly where the surface is: its open
        // edges run along the free edges, as chords of them. More open
        // length than that is a crack between faces the preview would show.
        let open = mesh_boundary_length(&welded);
        let exact = census.free_edge_length;
        if (open - exact).abs() > 0.01 * exact + 0.05 {
            return Err(Response::Error {
                stage: "tessellating".into(),
                message: backstop::cracked(who, exact, open),
            });
        }
        Some(SurfaceMeasure {
            body: body.name.map(str::to_owned),
            faces: census.faces,
            shells: census.shells,
            free_edges: census.free_edges,
            free_edge_length_mm: census.free_edge_length,
            boundary_loops: census.closed_loops,
            open_chains: census.open_chains,
        })
    } else {
        None
    };

    // The third backstop: a closed surface facing the wrong way, whatever
    // operation turned it. OpenCASCADE's validity check passes such a solid,
    // and every later reading of it is of everything but the part.
    if let Some(shell) = inward.first().filter(|_| kind == BodyKind::Solid) {
        return Err(Response::Error {
            stage: "tessellating".into(),
            message: backstop::inside_out(who, inward.len(), stats.bodies + stats.voids, shell.volume_mm3, shell.depth % 2 == 1),
        });
    }

    if mesh.faces.len() < topology.faces {
        return Err(Response::Error {
            stage: "tessellating".into(),
            message: backstop::faces_missing(who, topology.faces, mesh.faces.len()),
        });
    }

    breadcrumb("describing the faces");
    let faces = perceive::describe_faces(shape);
    Ok(Measured {
        mesh,
        deflection_mm: deflection,
        faces,
        edges,
        edge_pieces,
        logical,
        topology,
        kind,
        surface,
        mass: None,
        finished: false,
    })
}

/// What [`draw`] leaves for after the part is on screen: the mesh checked
/// against the solid's own volume, and the B-rep's figures. On a one-body
/// keycap these were 1.1 s of a mesh that took 0.09 s.
fn finish(measured: &mut Measured, body: &perceive::Body, who: &str) -> Result<(), Response> {
    let (shape, mesh, kind, deflection) = (body.shape, &measured.mesh, measured.kind, measured.deflection_mm);
    // The second backstop: a closed mesh of the wrong solid. See docs/GOTCHAS.md,
    // "A correct solid can mesh as a closed fragment of itself".
    breadcrumb("comparing the mesh's volume with the solid's");
    let (mesh_volume, mesh_area) = volume_and_area(mesh);
    let (solid_volume, solid_centre) =
        if kind == BodyKind::Solid { shape.volume_properties() } else { (mesh_volume, glam::DVec3::ZERO) };
    let allowed = 2.0 * mesh_area * deflection + 1e-6 * solid_volume.abs();
    // The integral misreads B-spline walls, by +257 % on a closed form
    // (docs/GOTCHAS.md, "The volume integral misreads a thickened pleat"), so
    // before refusing, ask whether every face's mesh covers the face; if it
    // does, the mesh's volume is the one reported.
    let integral_off = kind == BodyKind::Solid && (mesh_volume - solid_volume).abs() > allowed;
    let disagrees = integral_off
        && match shape.uncovered_faces(UV_COVER_TOLERANCE) {
            Ok(uncovered) if uncovered.is_empty() => {
                breadcrumb(&format!(
                    "the volume integral reads {solid_volume:.1} mm³ against the mesh's {mesh_volume:.1}, and every face's mesh covers the face: the integral is the one that is off"
                ));
                false
            }
            Ok(uncovered) => {
                breadcrumb(&format!("{} face(s) not covered by their mesh, first {:?}", uncovered.len(), uncovered[0]));
                true
            }
            Err(_) => true,
        };
    if disagrees {
        return Err(Response::Error {
            stage: "tessellating".into(),
            message: backstop::volume_off(who, solid_volume, mesh_volume, allowed, deflection),
        });
    }

    // The B-rep's own figures wherever its integrals hold, and nothing — so the
    // host reports the mesh's and says so — on a face they have misread. See
    // docs/GOTCHAS.md, "A part's volume is the B-rep's, except on derived surfaces".
    breadcrumb("integrating the area");
    measured.mass = (!integral_off && !shape.has_derived_surfaces()).then(|| {
        let (area, area_centre) = shape.surface_properties();
        let solid = kind == BodyKind::Solid;
        ExactMass {
            volume_mm3: solid.then_some(solid_volume),
            area_mm2: area,
            centroid: if solid { solid_centre } else { area_centre }.to_array(),
        }
    });
    measured.finished = true;
    Ok(())
}

impl Measured {
    /// Say what only the request knows: each face's tags and the nodes that
    /// made it, and the treatment that made each edge — one when every piece
    /// of it has the same owner.
    fn named(mut self, body: &perceive::Body, treatment_owners: &BTreeMap<EdgeKey, usize>) -> Self {
        for (face, tags) in self.faces.iter_mut().zip(&body.face_tags) {
            face.tags = tags.clone();
        }
        for (face, made_by) in self.faces.iter_mut().zip(body.made_by) {
            face.made_by = made_by.clone();
        }
        for ((_, edge), pieces) in self.edges.iter_mut().zip(&self.edge_pieces) {
            let owners: std::collections::HashSet<Option<usize>> =
                pieces.iter().map(|key| treatment_owners.get(key).copied()).collect();
            edge.treatment_node = if owners.len() == 1 { owners.into_iter().next().flatten() } else { None };
        }
        self
    }
}

/// Each body's measurement and each pair's fit, kept from one evaluate to
/// the next under the body's build key, so an edit re-meshes the bodies it
/// changed and re-measures the pairs one of them is in.
///
/// An entry answers only for the shape it was measured on — the mesh is on
/// that shape, and tag extents, the fit and an export read it there — so a
/// body the build cache dropped and built again is measured again. Entries the
/// last few documents have not asked for are dropped with the build cache's.
#[derive(Default)]
pub struct MeasureCache {
    bodies: HashMap<(Option<String>, String), KeptBody>,
    pairs: HashMap<(String, String), KeptPair>,
    /// Each pair a motion check is folded from, under what else it read and
    /// the two bodies' keys: see [`motion::Pair`].
    sweeps: HashMap<(String, String, String), KeptSweep>,
    /// What each unit took the last time it was swept, by what it reads
    /// besides the shapes: the order the next request starts them in.
    took: HashMap<String, (u64, u64)>,
    /// Each body as a motion sweep reads it, meshed afresh on a copy: under
    /// the body's name and build key, for the shape it was copied from.
    drawn: HashMap<(String, String), KeptDrawn>,
    /// Each pair of bodies cut along a seam, under the seam and both keys.
    joints: crate::seam::Kept,
    generation: u64,
    #[cfg(test)]
    measured: Vec<Option<String>>,
    #[cfg(test)]
    fitted: usize,
    #[cfg(test)]
    swept: usize,
}

struct KeptBody {
    shape: Shape,
    measured: Measured,
    overhang: Option<(OverhangAsk, Overhang)>,
    /// The shape's tight box, once a sweep has asked for it.
    extent: Option<Option<(glam::DVec3, glam::DVec3)>>,
    /// What a pair's bound reads of it, once one has.
    outline: Option<backend::Outline>,
    used: u64,
}

/// Everything an overhang reading depends on besides the body's shape.
#[derive(PartialEq)]
struct OverhangAsk {
    up: [u64; 3],
    declared: bool,
    threshold_deg: u64,
    face_tags: Vec<Vec<String>>,
}

/// A pair's fit, and its press-fit seat where it has one.
type Fitted = (FitReport, Option<crate::press_fit::Seat>);

/// A motion pair's sweep, on the two shapes it was swept on.
struct KeptSweep {
    shapes: [Shape; 2],
    swept: motion::Swept,
    used: u64,
}

/// A body meshed afresh for motion sweeps, and the shape it was copied from.
struct KeptDrawn {
    shape: Shape,
    copy: Shape,
    used: u64,
}

/// A pair's bound and its fit, each once something has asked for it.
struct KeptPair {
    shapes: [Shape; 2],
    fit: Option<Fitted>,
    bound: Option<f64>,
    used: u64,
}

impl MeasureCache {
    fn kept(&mut self, body: &perceive::Body, key: &Option<String>) -> Option<&mut KeptBody> {
        self.kept_as(body.name, body.shape, key)
    }

    fn kept_as(&mut self, name: Option<&str>, shape: &Shape, key: &Option<String>) -> Option<&mut KeptBody> {
        let kept = self.bodies.get_mut(&(name.map(str::to_owned), key.clone()?))?;
        kept.shape.is_same(shape).then(|| {
            kept.used = self.generation;
            kept
        })
    }

    /// The body drawn as finely as `fineness` asks, and `finish`ed too unless
    /// the request only draws: what the cache holds of it at least that finely
    /// is finished in place, never drawn again; a coarser kept mesh is refined.
    fn measure(&mut self, body: &perceive::Body, key: &Option<String>, who: &str, finish: bool, fineness: Fineness) -> Result<Measured, Response> {
        let mut wanted = None;
        if let Some(kept) = self.kept(body, key) {
            // A mesh at the shown deflection serves every request without reading the body's box.
            let deflection = *wanted.get_or_insert_with(|| {
                if kept.measured.deflection_mm <= fineness.shown { fineness.shown } else { fineness.for_shape(body.shape) }
            });
            if kept.measured.deflection_mm <= deflection {
                breadcrumb(&format!("{who}measured in the last build"));
                if finish && !kept.measured.finished {
                    self::finish(&mut kept.measured, body, who)?;
                }
                return Ok(kept.measured.clone());
            }
            breadcrumb(&format!("{who}meshed at {} mm in the last build; refined to {deflection} mm", kept.measured.deflection_mm));
        }
        let deflection = wanted.unwrap_or_else(|| fineness.for_shape(body.shape));
        let mut measured = draw(body, who, deflection)?;
        if finish {
            self::finish(&mut measured, body, who)?;
        }
        #[cfg(test)]
        self.measured.push(body.name.map(str::to_owned));
        if let Some(key) = key {
            self.bodies.insert(
                (body.name.map(str::to_owned), key.clone()),
                KeptBody {
                    shape: body.shape.clone(),
                    measured: measured.clone(),
                    overhang: None,
                    extent: None,
                    outline: None,
                    used: self.generation,
                },
            );
        }
        Ok(measured)
    }

    /// Hand a sweep of `body` the face description and tight box kept for this very shape.
    fn lend(&mut self, body: &mut perceive::Body, key: &Option<String>) {
        let Some(kept) = self.kept(body, key) else { return };
        let extent = *kept.extent.get_or_insert_with(|| body.shape.bounds_optimal());
        body.described = Some(kept.measured.faces.clone());
        body.extent = Some(extent);
    }

    fn overhang(&mut self, body: &perceive::Body, key: &Option<String>, measured: &Measured, up: glam::DVec3, declared: bool, threshold_deg: f64) -> Overhang {
        let ask = OverhangAsk { up: up.to_array().map(f64::to_bits), declared, threshold_deg: threshold_deg.to_bits(), face_tags: body.face_tags.clone() };
        let mut kept = self.kept(body, key);
        if let Some((_, found)) = kept.as_ref().and_then(|kept| kept.overhang.as_ref()).filter(|(asked, _)| *asked == ask) {
            return found.clone();
        }
        let found = overhang::overhang(body, &measured.mesh, &measured.faces, up, declared, threshold_deg);
        if let Some(kept) = kept.as_mut() {
            kept.overhang = Some((ask, found.clone()));
        }
        found
    }

    /// What is kept of the pair on these very shapes, if anything is.
    fn kept_pair(&mut self, first: (&Shape, &Option<String>), second: (&Shape, &Option<String>)) -> Option<&mut KeptPair> {
        let key = first.1.clone().zip(second.1.clone())?;
        let kept = self.pairs.get_mut(&key)?;
        (kept.shapes[0].is_same(first.0) && kept.shapes[1].is_same(second.0)).then(|| {
            kept.used = self.generation;
            kept
        })
    }

    /// The kept pair on these shapes, made empty if there is none.
    fn keep_pair(&mut self, first: (&Shape, &Option<String>), second: (&Shape, &Option<String>)) -> Option<&mut KeptPair> {
        let key = first.1.clone().zip(second.1.clone())?;
        if self.kept_pair(first, second).is_none() {
            let shapes = [first.0.clone(), second.0.clone()];
            self.pairs.insert(key.clone(), KeptPair { shapes, fit: None, bound: None, used: self.generation });
        }
        self.pairs.get_mut(&key)
    }

    /// The pair's fit as measured on these very shapes, if it was.
    fn held(&mut self, first: (&Shape, &Option<String>), second: (&Shape, &Option<String>)) -> Option<Fitted> {
        self.kept_pair(first, second)?.fit.clone()
    }

    /// The pair measured, `apart` when its bound has put the two apart.
    fn fit(&mut self, first: (&Shape, &Option<String>), second: (&Shape, &Option<String>), apart: bool) -> anyhow::Result<Fitted> {
        if let Some(fit) = self.held(first, second) {
            return Ok(fit);
        }
        let fit = if apart { (backend::fit_apart(first.0, second.0)?, None) } else { backend::fit_seated(first.0, second.0)? };
        #[cfg(test)]
        {
            self.fitted += 1;
        }
        if let Some(kept) = self.keep_pair(first, second) {
            kept.fit = Some(fit.clone());
        }
        Ok(fit)
    }

    /// The least the pair can be apart, from the two outlines: see
    /// [`backend::clear_by_at_least`].
    fn bound(
        &mut self,
        first: (&Shape, &Option<String>),
        second: (&Shape, &Option<String>),
        outlines: (&backend::Outline, &backend::Outline),
    ) -> f64 {
        if let Some(bound) = self.kept_pair(first, second).and_then(|kept| kept.bound) {
            return bound;
        }
        let bound = backend::clear_by_at_least((first.0, outlines.0), (second.0, outlines.1));
        if let Some(kept) = self.keep_pair(first, second) {
            kept.bound = Some(bound);
        }
        bound
    }

    /// What a pair's bound reads of this body.
    fn outline(&mut self, name: &str, shape: &Shape, key: &Option<String>) -> anyhow::Result<backend::Outline> {
        let Some(kept) = self.kept_as(Some(name), shape, key) else {
            return backend::Outline::of(shape);
        };
        if let Some(outline) = &kept.outline {
            return Ok(outline.clone());
        }
        let outline = backend::Outline::of(shape)?;
        kept.outline = Some(outline.clone());
        Ok(outline)
    }

    /// Every motion check in `specs` and every check of `mechanism`
    /// measured, each folded from its pairs: a pair swept before on these
    /// very shapes is read back, and the rest are swept, side by side, within
    /// `within`, and kept. Then whether this request finished any pair.
    fn motions(
        &mut self,
        part: &backend::BuiltPart,
        specs: &[MotionSpec],
        mechanism: Option<&MechanismSpec>,
        within: Option<motion::Within>,
    ) -> anyhow::Result<(motion::Folded, bool)> {
        let pairs = motion::pairs(part, specs, mechanism);
        let contexts: Vec<String> = pairs.iter().map(motion::Pair::context).collect();
        let body = |name: &str| part.bodies.iter().zip(&part.keys).find(|(body, _)| body.name == name).map(|(body, key)| (&body.shape, key));
        let held: Vec<Option<((String, String, String), [&Shape; 2])>> = pairs
            .iter()
            .zip(&contexts)
            .map(|(pair, context)| {
                let [first, second] = pair.bodies().map(body);
                let ((a, Some(a_key)), (b, Some(b_key))) = (first?, second?) else { return None };
                Some(((context.clone(), a_key.clone(), b_key.clone()), [a, b]))
            })
            .collect();
        let generation = self.generation;
        let took: Vec<Option<u64>> = contexts
            .iter()
            .map(|context| {
                let (ms, used) = self.took.get_mut(context)?;
                *used = generation;
                Some(*ms)
            })
            .collect();
        let kept: Vec<Option<motion::Swept>> = held
            .iter()
            .map(|held| {
                let (key, [a, b]) = held.as_ref()?;
                let kept = self.sweeps.get_mut(key)?;
                (kept.shapes[0].is_same(a) && kept.shapes[1].is_same(b)).then(|| {
                    kept.used = generation;
                    kept.swept.clone()
                })
            })
            .collect();
        let fresh: Vec<bool> = kept.iter().map(Option::is_none).collect();
        #[cfg(test)]
        {
            self.swept += fresh.iter().filter(|fresh| **fresh).count();
        }
        let mut drawn: HashMap<String, Shape> = HashMap::new();
        for (body, key) in part.bodies.iter().zip(&part.keys) {
            let Some(kept) = key.as_ref().and_then(|key| self.drawn.get_mut(&(body.name.clone(), key.clone()))) else { continue };
            if kept.shape.is_same(&body.shape) {
                kept.used = generation;
                drawn.insert(body.name.clone(), kept.copy.clone());
            }
        }
        let swept = motion::sweep(part, &pairs, kept, &took, within, &mut drawn);
        for (body, key) in part.bodies.iter().zip(&part.keys) {
            if let (Some(key), Some(copy)) = (key, drawn.remove(&body.name)) {
                self.drawn.insert((body.name.clone(), key.clone()), KeptDrawn { shape: body.shape.clone(), copy, used: generation });
            }
        }
        let mut finished = false;
        for (((swept, held), fresh), context) in swept.iter().zip(held).zip(fresh).zip(contexts) {
            if let (Ok(swept), true) = (swept, fresh) {
                finished = true;
                self.took.insert(context, (swept.ms(), generation));
                if let Some((key, [a, b])) = held {
                    self.sweeps.insert(key, KeptSweep { shapes: [a.clone(), b.clone()], swept: swept.clone(), used: generation });
                }
            }
        }
        Ok((motion::fold(specs, mechanism, &pairs, swept)?, finished))
    }

    /// One document older: what the last `keep` have not asked for is gone.
    pub(crate) fn turn(&mut self, keep: u64) {
        self.generation += 1;
        let generation = self.generation;
        self.bodies.retain(|_, kept| generation - kept.used <= keep);
        self.pairs.retain(|_, kept| generation - kept.used <= keep);
        self.joints.turn(keep);
        self.sweeps.retain(|_, kept| generation - kept.used <= keep);
        self.took.retain(|_, (_, used)| generation - *used <= keep);
        self.drawn.retain(|_, kept| generation - kept.used <= keep);
    }
}

/// The reply's buffers, one body appended after another. Face numbers,
/// triangle starts and face adjacency all shift by every body before,
/// references included, so every index in the reply reads against the whole
/// part; appending a single unnamed body changes nothing, which is what keeps
/// a one-solid reply as it was.
#[derive(Default)]
struct Assembled {
    positions: Vec<f32>,
    normals: Vec<f32>,
    indices: Vec<u32>,
    face_runs: Vec<FaceRun>,
    faces: Vec<FaceSummary>,
    edges: Vec<KeyedEdge>,
    /// The part's own faces and edges; a reference body's are drawn but
    /// not counted.
    topology: Topology,
    /// Face numbers given out so far, every body's: the next body's first.
    /// The shape's own count rather than `faces.len()`, which is empty when a
    /// description does not parse (`perceive::describe_faces`) and would let
    /// that body's faces collide with the next.
    numbered_faces: usize,
    bodies: Vec<BodySpan>,
    /// The part's own bodies' kinds, which decide the part's.
    kinds: Vec<BodyKind>,
    /// The part's own bodies' exact figures, `None` where the mesh's stand in.
    masses: Vec<Option<ExactMass>>,
    surfaces: Vec<SurfaceMeasure>,
    /// The coarsest deflection any body was meshed at, mm.
    deflection_mm: f64,
}

impl Assembled {
    fn append(&mut self, body: Option<&str>, reference: bool, measured: Measured) {
        let Measured {
            mesh,
            deflection_mm,
            mut faces,
            mut edges,
            edge_pieces: _,
            logical: _,
            topology,
            kind,
            surface,
            mass,
            finished: _,
        } = measured;
        if !reference {
            self.kinds.push(kind);
            self.masses.push(mass);
        }
        self.surfaces.extend(surface);
        self.deflection_mm = self.deflection_mm.max(deflection_mm);
        let vertex_offset = (self.positions.len() / 3) as u32;
        let face_offset = self.numbered_faces as u32;
        let triangle_offset = (self.indices.len() / 3) as u32;

        self.positions.extend(
            mesh.vertices
                .iter()
                .flat_map(|v| [v.x as f32, v.y as f32, v.z as f32]),
        );
        self.normals.extend(
            mesh.normals
                .iter()
                .flat_map(|n| [n.x as f32, n.y as f32, n.z as f32]),
        );
        self.indices
            .extend(mesh.indices.iter().map(|i| *i as u32 + vertex_offset));
        self.face_runs.extend(mesh.faces.iter().map(|run| FaceRun {
            face: run.face as u32 + face_offset,
            start: run.start as u32 + triangle_offset,
            count: run.count as u32,
        }));
        for face in &mut faces {
            for adjacent in &mut face.adjacent {
                *adjacent += face_offset;
            }
            face.body = body.map(str::to_owned);
        }
        self.faces.extend(faces);
        for (_, edge) in &mut edges {
            edge.body = body.map(str::to_owned);
        }
        self.edges.extend(edges);
        if let Some(name) = body {
            self.bodies.push(BodySpan {
                name: name.to_owned(),
                kind,
                reference,
                faces: topology.faces,
                edges: topology.edges,
                triangle_start: triangle_offset as usize,
                triangle_count: mesh.indices.len() / 3,
                mass,
            });
        }
        self.numbered_faces += topology.faces;
        if !reference {
            self.topology.faces += topology.faces;
            self.topology.edges += topology.edges;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parcad_core::graph::Doc;

    /// A body drawn and finished, as an evaluate that is not only drawing has it.
    fn measure(body: &perceive::Body, who: &str) -> Result<Measured, Response> {
        let mut measured = draw(body, who, crate::protocol::SHOWN_DEFLECTION_MM)?;
        finish(&mut measured, body, who)?;
        Ok(measured)
    }

    fn served(doc: serde_json::Value) -> Success {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
        }))
        .unwrap();
        match run(request, &mut backend::BuildCache::default()) {
            Response::Ok(success) => *success,
            other => panic!("{other:?}"),
        }
    }

    /// The reply to `doc` from a worker holding `cache`, as JSON without its
    /// timings: what a warm worker and a fresh one must agree on.
    fn reply(doc: &serde_json::Value, cache: &mut BuildCache, uncached: bool) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "uncached": uncached,
        }))
        .unwrap();
        let mut reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    fn fresh(doc: &serde_json::Value) -> serde_json::Value {
        reply(doc, &mut BuildCache::default(), false)
    }

    /// A block with its upright edges rounded, a peg standing in a blind hole
    /// of it and a plate 3 mm off: a treatment, a pair that touches and two
    /// that are clear. `peg_r` is the edit, and `padding` is how many unused
    /// nodes sit ahead of everything, which renumbers the rest.
    fn three_bodies(peg_r: f64, padding: usize) -> serde_json::Value {
        let mut nodes: Vec<serde_json::Value> = (0..padding).map(|_| serde_json::json!({"op":"sphere","r":1})).collect();
        let at = |i: usize| padding + i;
        nodes.extend([
            serde_json::json!({"op":"cuboid","size":{"x":20,"y":20,"z":10}}),
            serde_json::json!({"op":"cylinder","r":3,"h":6}),
            serde_json::json!({"op":"translate","child":at(1),"by":{"x":0,"y":0,"z":5}}),
            serde_json::json!({"op":"difference","base":at(0),"tools":[at(2)],"blend":0}),
            serde_json::json!({"op":"fillet","child":at(3),"radius":2,"selector":"|Z"}),
            serde_json::json!({"op":"cylinder","r":peg_r,"h":12,"tag":"peg"}),
            serde_json::json!({"op":"translate","child":at(5),"by":{"x":0,"y":0,"z":8}}),
            serde_json::json!({"op":"cuboid","size":{"x":20,"y":20,"z":2}}),
            serde_json::json!({"op":"translate","child":at(7),"by":{"x":0,"y":0,"z":-9}}),
            serde_json::json!({"op":"bodies","bodies":[
                {"name":"block","child":at(4)},{"name":"peg","child":at(6)},{"name":"plate","child":at(8)}]}),
        ]);
        serde_json::json!({"units":"mm","root":nodes.len() - 1,"nodes":nodes})
    }

    /// A cube, and beside it a column under a wider cap: the cap's underside
    /// is the one face that overhangs, and it is numbered as the part numbers
    /// its faces, past the cube's six, which is the number a window lights.
    #[test]
    fn an_overhanging_face_is_numbered_in_the_part() {
        let doc = serde_json::json!({"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"cuboid","size":{"x":4,"y":4,"z":10}},
            {"op":"cuboid","size":{"x":12,"y":12,"z":2}},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":6}},
            {"op":"union","children":[1,3],"blend":0},
            {"op":"translate","child":4,"by":{"x":30,"y":0,"z":0}},
            {"op":"bodies","bodies":[{"name":"cube","child":0},{"name":"tee","child":5}]}]});
        let whole = fresh(&doc);
        let tee = whole["overhang"].as_array().unwrap().iter().find(|o| o["body"] == "tee").expect("the tee is measured");
        let lit: Vec<usize> = tee["down_faces"].as_array().unwrap().iter().map(|f| f.as_u64().unwrap() as usize).collect();
        assert_eq!(lit.len(), 1, "{tee}");
        let face = &whole["faces"][lit[0]];
        assert_eq!((face["body"].as_str(), face["surface"]["direction"][2].as_f64()), (Some("tee"), Some(-1.0)), "face {}: {face}", lit[0]);
    }

    /// A plate tilted 40° leans its underside 40° from the bed: overhang at
    /// the default 45°, not at a brief's 30°. Asked at one angle and then the
    /// other, the worker meshes the body once and answers each as a fresh one.
    #[test]
    fn a_kept_body_answers_each_overhang_angle_with_its_own_numbers() {
        let at = |brief: serde_json::Value| {
            let mut doc = serde_json::json!({"units":"mm","root":1,"nodes":[
                {"op":"cuboid","size":{"x":20,"y":20,"z":2}},
                {"op":"rotate","child":0,"axis":{"x":1,"y":0,"z":0},"degrees":40}]});
            if !brief.is_null() {
                doc["brief"] = brief;
            }
            doc
        };
        let default = at(serde_json::Value::Null);
        let stated = at(serde_json::json!({"overhangFromBedDeg": 30}));
        let mut cache = BuildCache::default();
        let steep = reply(&default, &mut cache, false);
        let laxer = reply(&stated, &mut cache, false);
        assert_eq!(cache.measures.measured.len(), 1, "one body, meshed once");
        let measured = |r: &serde_json::Value| (r["overhang"][0]["threshold_deg"].as_f64(), r["overhang"][0]["face_count"].as_u64());
        assert_eq!(measured(&steep), (Some(45.0), Some(1)), "{}", steep["overhang"]);
        assert_eq!(measured(&laxer), (Some(30.0), Some(0)), "{}", laxer["overhang"]);
        assert_eq!(laxer, fresh(&stated));
        assert_eq!(reply(&default, &mut cache, false), fresh(&default));
    }

    /// The same part again measures nothing, and says what a fresh worker says.
    #[test]
    fn an_unchanged_part_is_answered_from_what_was_measured() {
        let doc = three_bodies(2.0, 0);
        let mut cache = BuildCache::default();
        let first = reply(&doc, &mut cache, false);
        assert_eq!(cache.measures.measured.len(), 3);
        assert_eq!(cache.measures.fitted, 3);
        let again = reply(&doc, &mut cache, false);
        assert_eq!(cache.measures.measured.len(), 3, "a body was measured twice: {:?}", cache.measures.measured);
        assert_eq!(cache.measures.fitted, 3, "a pair was fitted twice");
        assert_eq!(again, first);
        assert_eq!(again, fresh(&doc));
    }

    /// An edit to one body re-measures that body and the pairs it is in, and
    /// the reply is the one a worker that never saw the part gives.
    #[test]
    fn an_edit_measures_the_body_it_changed_and_its_pairs() {
        let mut cache = BuildCache::default();
        reply(&three_bodies(2.0, 0), &mut cache, false);
        let edited = three_bodies(2.5, 0);
        let warm = reply(&edited, &mut cache, false);
        assert_eq!(cache.measures.measured[3..], [Some("peg".to_owned())]);
        assert_eq!(cache.measures.fitted, 5, "block-peg and peg-plate, not block-plate");
        assert_eq!(warm, fresh(&edited));
    }

    /// A flap that turns a quarter about z, beside three posts it must clear;
    /// the third stands `post_x` along x.
    fn flap_and_posts(post_x: f64) -> serde_json::Value {
        let mut nodes = Vec::new();
        let mut bodies = Vec::new();
        let post = [4.0, 4.0, 10.0];
        for (name, size, at) in [
            ("flap", [10.0, 2.0, 10.0], [5.0, 0.0, 5.0]),
            ("a", post, [20.0, 0.0, 5.0]),
            ("b", post, [0.0, 20.0, 5.0]),
            ("c", post, [post_x, 0.0, 5.0]),
        ] {
            nodes.push(serde_json::json!({"op":"cuboid","size":{"x":size[0],"y":size[1],"z":size[2]}}));
            nodes.push(serde_json::json!({"op":"translate","child":nodes.len() - 1,"by":{"x":at[0],"y":at[1],"z":at[2]}}));
            bodies.push(serde_json::json!({"name":name,"child":nodes.len() - 1}));
        }
        nodes.push(serde_json::json!({"op":"bodies","bodies":bodies}));
        serde_json::json!({"units":"mm","root":nodes.len() - 1,"nodes":nodes})
    }

    /// What a worker holding `cache` answers when asked to turn the flap past the posts.
    fn turned(doc: &serde_json::Value, cache: &mut BuildCache) -> serde_json::Value {
        turned_within(doc, cache, serde_json::Value::Null)
    }

    /// [`turned`], the motion pairs swept `within` that much time.
    fn turned_within(doc: &serde_json::Value, cache: &mut BuildCache, within: serde_json::Value) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
            "perceive": {"motions": [{
                "body": "flap", "against": ["a", "b", "c"],
                "motion": {"kind": "turn", "axis": [0, 0, 1], "at": [0, 0, 0], "degrees": [0, 90]},
                "reading": {"kind": "clear", "at_least_mm": 0.3},
            }], "motions_within": within},
        }))
        .unwrap();
        let reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "perceived", "{reply}");
        reply
    }

    /// Out of time, a motion check answers what it is still to sweep and
    /// keeps what it swept: with no time even for its first pair it says so
    /// and keeps nothing, and given time for that one alone it finishes one
    /// pair a request, and the last request's answer is the one a single
    /// request with no deadline gives.
    #[test]
    fn a_motion_check_out_of_time_carries_on_in_the_next_request() {
        let doc = flap_and_posts(-20.0);
        let mut cache = BuildCache::default();
        let none = turned_within(&doc, &mut cache, serde_json::json!({"soft_ms": 0, "hard_ms": 0}));
        assert_eq!(none["motions_left"], serde_json::json!({"swept": 0, "of": 3, "stalled": true}));
        let one_each = serde_json::json!({"soft_ms": 0, "hard_ms": 600_000});
        for swept in 1..=2 {
            let partly = turned_within(&doc, &mut cache, one_each.clone());
            assert_eq!(partly["motions_left"], serde_json::json!({"swept": swept, "of": 3, "stalled": false}));
            assert!(partly.get("motions").is_none(), "no check is answered before every pair is in");
        }
        let last = turned_within(&doc, &mut cache, one_each);
        assert!(last.get("motions_left").is_none(), "{last}");
        assert_eq!(last, turned(&doc, &mut BuildCache::default()));
    }

    /// A motion check is kept pair by pair: asked again, nothing is swept;
    /// after one post moves, only the pair with that post is, and the answer
    /// is the one a worker that never saw the part gives.
    #[test]
    fn a_motion_check_is_swept_again_only_for_the_body_that_changed() {
        let mut cache = BuildCache::default();
        let first = turned(&flap_and_posts(-20.0), &mut cache);
        assert_eq!(cache.measures.swept, 3);
        assert_eq!(turned(&flap_and_posts(-20.0), &mut cache), first);
        assert_eq!(cache.measures.swept, 3, "every pair kept");
        let moved = turned(&flap_and_posts(-22.0), &mut cache);
        assert_eq!(cache.measures.swept, 4, "the flap against post c, and no other");
        assert_eq!(moved, turned(&flap_and_posts(-22.0), &mut BuildCache::default()));
    }

    /// Nodes inserted ahead of the part renumber it: the kept measurement
    /// still answers, and a rounded edge names the fillet's new node.
    #[test]
    fn a_renumbered_part_reads_its_edges_treatment_under_the_new_id() {
        let mut cache = BuildCache::default();
        reply(&three_bodies(2.0, 0), &mut cache, false);
        let renumbered = three_bodies(2.0, 2);
        let warm = reply(&renumbered, &mut cache, false);
        assert_eq!(cache.measures.measured.len(), 3, "the bodies are what they were");
        let owners: std::collections::BTreeSet<u64> =
            warm["edges"].as_array().unwrap().iter().filter_map(|edge| edge["treatment_node"].as_u64()).collect();
        assert_eq!(owners.into_iter().collect::<Vec<_>>(), [6], "the fillet is node 6 now");
        assert_eq!(warm, fresh(&renumbered));
    }

    /// A measurement the last two documents have not asked for is dropped, and
    /// asking again about one document is no new one.
    #[test]
    fn a_measurement_unused_by_two_other_documents_is_dropped() {
        let cube = |x: f64| serde_json::json!({"units":"mm","root":0,"nodes":[{"op":"cuboid","size":{"x":x,"y":4,"z":4}}]});
        let held = |cache: &BuildCache| (cache.measures.bodies.len(), cache.measures.pairs.len());
        let mut cache = BuildCache::default();
        reply(&three_bodies(2.0, 0), &mut cache, false);
        assert_eq!(held(&cache), (3, 3));
        for _ in 0..3 {
            reply(&cube(4.0), &mut cache, false);
            assert_eq!(held(&cache), (4, 3), "kept through one, however often it is asked for");
        }
        reply(&cube(5.0), &mut cache, false);
        reply(&cube(6.0), &mut cache, false);
        assert_eq!(held(&cache), (3, 0));
    }

    /// A part's four variants, judged in turn and then again after an edit:
    /// while the worker holds little, each finds what its last turn measured.
    #[test]
    fn four_documents_in_turn_each_find_what_they_measured() {
        let mut cache = BuildCache::default();
        cache.keep_within(0);
        for _ in 0..2 {
            for variant in 0..4 {
                reply(&three_bodies(2.0 + f64::from(variant), 0), &mut cache, false);
            }
        }
        assert_eq!(cache.measures.measured.len(), 6, "the two bodies every variant shares once, the third once each: {:?}", cache.measures.measured);
    }

    fn held(doc: &serde_json::Value, cache: &mut BuildCache) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "pairs": "held",
        }))
        .unwrap();
        let mut reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    fn drawn(doc: &serde_json::Value, cache: &mut BuildCache) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "drawing": true,
        }))
        .unwrap();
        let mut reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// A reply for drawing leaves out what is not drawn — the exact figures,
    /// the overhang, the tag extents, the pairs — and says so; the evaluate
    /// after it finishes the bodies it meshed, and answers as a fresh worker.
    #[test]
    fn a_part_drawn_first_is_finished_without_meshing_it_again() {
        let doc = three_bodies(2.0, 0);
        let whole = fresh(&doc);
        let mut cache = BuildCache::default();
        let first = drawn(&doc, &mut cache);
        assert_eq!((first["drawing"].as_bool(), first["pairs_left"].as_u64()), (Some(true), Some(3)));
        for absent in ["mass", "overhang", "tag_extents"] {
            assert!(first.get(absent).is_none_or(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty)), "{absent}: {}", first[absent]);
        }
        assert!(whole["mass"].is_object() && !whole["overhang"].as_array().unwrap().is_empty());
        for drawn_the_same in ["positions", "indices", "face_runs", "faces", "edges", "topology"] {
            assert_eq!(first[drawn_the_same], whole[drawn_the_same], "{drawn_the_same}");
        }
        let mut without_pairs = whole.clone();
        without_pairs["between"] = serde_json::json!([]);
        without_pairs["pairs_left"] = serde_json::json!(3);
        assert_eq!(held(&doc, &mut cache), without_pairs);
        assert_eq!(cache.measures.measured.len(), 3, "finished, not meshed again");
    }

    fn overview(doc: &serde_json::Value, cache: &mut BuildCache) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "mesh_for": "overview",
        }))
        .unwrap();
        let mut reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// An overview mesh of a free-form body is a five-thousandth of its
    /// diagonal: the arch 300 mm wide at the 0.05 mm ceiling, one 15 mm wide
    /// and a ball of any size as finely as a shown mesh. Shown afterwards,
    /// the kept mesh is refined and the reply is a fresh worker's; measured
    /// again, the finer mesh is kept.
    #[test]
    fn an_overview_mesh_follows_the_size_and_is_refined_when_shown() {
        let arch = |w: f64| {
            serde_json::json!({"units":"mm","root":0,"nodes":[{"op":"extrude","height":30,"draft":0,
                "profile":[[-w / 2.0, 0], [w / 2.0, 0], {"bezier": [[0, w]]}]}]})
        };
        let mut cache = BuildCache::default();
        let measured = overview(&arch(300.0), &mut cache);
        let shown = fresh(&arch(300.0));
        assert_eq!((measured["deflection_mm"].as_f64(), shown["deflection_mm"].as_f64()), (Some(0.05), Some(0.01)));
        let triangles = |reply: &serde_json::Value| reply["indices"].as_array().unwrap().len() / 3;
        assert!(triangles(&measured) * 2 < triangles(&shown), "{} against {}", triangles(&measured), triangles(&shown));
        assert_eq!(reply(&arch(300.0), &mut cache, false), shown, "refined to what a fresh worker shows");
        assert_eq!(overview(&arch(300.0), &mut cache), shown, "the finer mesh serves an overview");
        assert_eq!(cache.measures.measured.len(), 2, "meshed for an overview, then for showing, then neither");
        assert_eq!(overview(&arch(15.0), &mut BuildCache::default()), fresh(&arch(15.0)), "a small body is meshed as finely either way");
        let ball = serde_json::json!({"units":"mm","root":0,"nodes":[{"op":"sphere","r":100}]});
        assert_eq!(overview(&ball, &mut BuildCache::default()), fresh(&ball), "an analytic body is meshed as finely either way");
    }

    /// The jar of `examples/screw-top-jar.js` at its usual height, standing on
    /// `floor` mm and bored to `bore_r`; its neck's top edge cut at 45° with
    /// `lead_in`, and a hole through its floor with `drained`.
    fn jar(floor: f64, bore_r: f64, lead_in: bool, drained: bool) -> serde_json::Value {
        let (height, wall) = (45.0, 2.0);
        let mut nodes: Vec<serde_json::Value> = Vec::new();
        let add = |nodes: &mut Vec<serde_json::Value>, node: serde_json::Value| {
            nodes.push(node);
            nodes.len() - 1
        };
        let raised = |nodes: &mut Vec<serde_json::Value>, node: serde_json::Value, z: f64| {
            let child = add(nodes, node);
            add(nodes, serde_json::json!({"op":"translate","child":child,"by":{"x":0,"y":0,"z":z}}))
        };
        let cylinder = |r: f64, h: f64| serde_json::json!({"op":"cylinder","r":r,"h":h});
        let cut = |base: usize, tool: usize| serde_json::json!({"op":"difference","base":base,"tools":[tool],"blend":0});

        let body = raised(&mut nodes, cylinder(25.0, height), height / 2.0);
        let thread = serde_json::json!({"op":"thread","diameter":40,"pitch":3,"from":-4.5,"to":4.5,"shift":-0.25});
        let neck = raised(&mut nodes, thread, height + 3.0);
        let mut jar = add(&mut nodes, serde_json::json!({"op":"union","children":[body, neck],"blend":0}));
        let bore = raised(&mut nodes, cylinder(bore_r, 13.0), height + 3.5);
        jar = add(&mut nodes, cut(jar, bore));
        let cavity_h = height - floor - wall;
        let cavity = raised(&mut nodes, cylinder(25.0 - wall, cavity_h), floor + cavity_h / 2.0);
        jar = add(&mut nodes, cut(jar, cavity));
        if lead_in {
            let around = raised(&mut nodes, cylinder(24.0, 4.0), height + 8.0);
            let cone = serde_json::json!({"op":"revolve","profile":[[0,-3],[21,-3],[15,3],[0,3]]});
            let kept = raised(&mut nodes, cone, height + 8.0);
            let ring = add(&mut nodes, cut(around, kept));
            jar = add(&mut nodes, cut(jar, ring));
        }
        if drained {
            let drain = add(&mut nodes, cylinder(3.0, 10.0));
            jar = add(&mut nodes, cut(jar, drain));
        }
        let root = add(&mut nodes, serde_json::json!({"op":"bodies","bodies":[{"name":"jar","child":jar}]}));
        serde_json::json!({"units":"mm","root":root,"nodes":nodes})
    }

    /// An edit keeps the faces it does not touch, and the mesh on them: the
    /// part edited closes, and reads as a fresh worker reads it, whatever the
    /// overhang check cut the part before it into. See docs/GOTCHAS.md, "A
    /// kept face met a neighbour meshed finer".
    #[test]
    fn an_edited_jar_is_meshed_as_a_fresh_worker_meshes_it() {
        let as_drawn = jar(2.0, 17.0, false, false);
        for (what, edited) in [
            ("a 3 mm floor", jar(3.0, 17.0, false, false)),
            ("a 16.5 mm bore", jar(2.0, 16.5, false, false)),
            ("a lead-in on the neck", jar(2.0, 17.0, true, false)),
        ] {
            for (before, after, way) in [(&as_drawn, &edited, "to"), (&edited, &as_drawn, "from")] {
                let mut cache = BuildCache::default();
                overview(before, &mut cache);
                assert!(overview(after, &mut cache) == overview(after, &mut BuildCache::default()), "{way} {what}: the warm reply is not the fresh one");
            }
        }
    }

    /// The window asks for a finer mesh than a reply does, of the same worker:
    /// a part drawn finely between two overviews leaves some of the faces they
    /// share finer than their neighbours, and the second overview still closes.
    #[test]
    fn faces_kept_at_two_finenesses_are_meshed_to_meet() {
        let mut cache = BuildCache::default();
        overview(&jar(2.0, 17.0, false, false), &mut cache);
        reply(&jar(2.0, 17.0, false, true), &mut cache, false);
        let edited = jar(3.0, 17.0, false, false);
        assert!(overview(&edited, &mut cache) == overview(&edited, &mut BuildCache::default()), "the warm reply is not the fresh one");
    }

    #[test]
    fn a_deflection_outside_what_the_worker_meshes_at_is_refused() {
        let doc = serde_json::json!({"units":"mm","root":0,"nodes":[{"op":"sphere","r":1}]});
        for deflection in [0.001, 2.0, f64::NAN] {
            let mut request: Request = serde_json::from_value(serde_json::json!({
                "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
            }))
            .unwrap();
            request.deflection = deflection;
            match run(request, &mut BuildCache::default()) {
                Response::Error { stage, message } => {
                    assert_eq!(stage, "reading the request");
                    assert!(message.contains("0.01 to 1 mm"), "{message}");
                }
                other => panic!("{deflection}: {other:?}"),
            }
        }
    }

    fn fit_pairs(doc: &serde_json::Value, cache: &mut BuildCache, within_ms: Option<u64>) -> PairsFitted {
        fit_pairs_knowing(doc, cache, within_ms, &[])
    }

    fn fit_pairs_knowing(doc: &serde_json::Value, cache: &mut BuildCache, within_ms: Option<u64>, known: &[BodyFit]) -> PairsFitted {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
            "fit_pairs": { "within_ms": within_ms, "known": known },
        }))
        .unwrap();
        match run(request, cache) {
            Response::Pairs(fitted) => *fitted,
            other => panic!("{other:?}"),
        }
    }

    fn within(doc: &serde_json::Value, cache: &mut BuildCache, ms: u64) -> serde_json::Value {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "pairs": { "within": ms },
        }))
        .unwrap();
        let mut reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// An evaluate with a deadline already past starts no pair, not even
    /// the first, and is otherwise the whole evaluate; with time to spare it
    /// is the whole evaluate.
    #[test]
    fn an_evaluate_past_its_pair_deadline_leaves_every_pair_to_measure() {
        let doc = three_bodies(2.0, 0);
        let whole = fresh(&doc);
        let mut cache = BuildCache::default();
        let mut without_pairs = whole.clone();
        without_pairs["between"] = serde_json::json!([]);
        without_pairs["pairs_left"] = serde_json::json!(3);
        assert_eq!(within(&doc, &mut cache, 0), without_pairs);
        assert_eq!(cache.measures.fitted, 0);
        assert_eq!(within(&doc, &mut BuildCache::default(), 600_000), whole);
    }

    /// Pairs the host already holds are skipped by a worker that never
    /// measured them, and what it does measure, merged with them, is an
    /// evaluate's list.
    #[test]
    fn known_pairs_are_neither_measured_nor_counted() {
        let doc = three_bodies(2.0, 0);
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
        }))
        .unwrap();
        let whole = match run(request, &mut BuildCache::default()) {
            Response::Ok(success) => *success,
            other => panic!("{other:?}"),
        };
        let mut cache = BuildCache::default();
        let fitted = fit_pairs_knowing(&doc, &mut cache, Some(0), &whole.between[..1]);
        assert_eq!((fitted.between.len(), fitted.left, cache.measures.fitted), (1, 1, 1));
        assert_eq!((fitted.between[0].a.as_str(), fitted.between[0].b.as_str()), ("block", "plate"));

        let held = Success { between: vec![whole.between[0].clone()], pairs_left: 2, ..whole.clone() };
        let held = held.with_pairs_fitted(fitted);
        assert_eq!(held.pairs_left, 1);
        let rest = fit_pairs_knowing(&doc, &mut cache, None, &whole.between[..2]);
        assert_eq!((rest.between.len(), rest.left, cache.measures.fitted), (1, 0, 2));
        let merged = held.with_pairs_fitted(rest);
        assert_eq!(merged.pairs_left, 0);
        assert_eq!(serde_json::to_value(&merged.between).unwrap(), serde_json::to_value(&whole.between).unwrap());
    }

    /// An evaluate that holds its pairs back measures none, and the pairs
    /// measured after it are the ones a whole evaluate lists; the next
    /// evaluate holds them all.
    #[test]
    fn held_pairs_are_measured_after_the_mesh_and_equal_an_evaluate_s() {
        let doc = three_bodies(2.0, 0);
        let whole = fresh(&doc);
        let mut cache = BuildCache::default();
        let first = held(&doc, &mut cache);
        assert_eq!((cache.measures.fitted, first["pairs_left"].as_u64()), (0, Some(3)));
        assert_eq!(first["between"], serde_json::json!([]));
        let mut without_pairs = whole.clone();
        without_pairs["between"] = serde_json::json!([]);
        without_pairs["pairs_left"] = serde_json::json!(3);
        assert_eq!(first, without_pairs, "everything but the pairs is the whole evaluate's");

        let fitted = fit_pairs(&doc, &mut cache, None);
        assert_eq!(fitted.left, 0);
        assert_eq!(serde_json::to_value(&fitted.between).unwrap(), whole["between"]);
        assert_eq!(cache.measures.measured.len(), 3, "measuring the pairs built and meshed nothing again");
        assert_eq!(held(&doc, &mut cache), whole, "and the next evaluate holds every one");
        assert_eq!(cache.measures.fitted, 3);
    }

    /// A worker that never built the part meshes its bodies before it fits
    /// them, and finds what an evaluate does.
    #[test]
    fn pairs_asked_of_a_fresh_worker_are_an_evaluate_s() {
        let doc = three_bodies(2.0, 0);
        let mut cache = BuildCache::default();
        let fitted = fit_pairs(&doc, &mut cache, None);
        assert_eq!((fitted.left, cache.measures.measured.len()), (0, 3));
        assert_eq!(serde_json::to_value(&fitted.between).unwrap(), fresh(&doc)["between"]);
        assert_eq!(reply(&doc, &mut cache, false), fresh(&doc), "and what it measured is what it kept");
    }

    /// Pairs measured within a time measure at least one each, and pick up
    /// where the last left off.
    #[test]
    fn pairs_measured_within_no_time_still_measure_one_each() {
        let doc = three_bodies(2.0, 0);
        let mut cache = BuildCache::default();
        held(&doc, &mut cache);
        let counts: Vec<(usize, usize)> = (0..3)
            .map(|_| fit_pairs(&doc, &mut cache, Some(0)))
            .map(|fitted| (fitted.between.len(), fitted.left))
            .collect();
        assert_eq!(counts, [(1, 2), (2, 1), (3, 0)]);
        assert_eq!(cache.measures.fitted, 3);
        assert_eq!(held(&doc, &mut cache), fresh(&doc));
    }

    /// A request with `fields` beside the part, and the worker's answer as
    /// JSON without its timings.
    fn asked(doc: &serde_json::Value, cache: &mut BuildCache, fields: serde_json::Value) -> serde_json::Value {
        let mut request = serde_json::json!({ "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null });
        request.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let mut reply = serde_json::to_value(run(serde_json::from_value(request).unwrap(), cache)).unwrap();
        assert!(reply["status"] == "ok" || reply.get("left").is_some(), "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// Bounded, the far pair is settled on a figure its measure never
    /// undercuts and the near ones are measured as a whole evaluate measures
    /// them; asked for the far pair's body, the worker measures it too.
    #[test]
    fn a_far_pair_is_bounded_until_its_body_is_asked_for() {
        let doc = three_bodies(2.0, 0);
        let whole = fresh(&doc);
        let mut cache = BuildCache::default();
        let bounded = asked(&doc, &mut cache, serde_json::json!({ "exactly": { "nearest": 1 } }));
        assert_eq!(cache.measures.fitted, 2, "the touch and the nearest clear pair");
        assert_eq!(bounded["between"].as_array().unwrap()[..2], whole["between"].as_array().unwrap()[..2]);
        let (far, exact) = (&bounded["between"][2], whole["between"][2]["clearance_mm"].as_f64().unwrap());
        assert_eq!((far["a"].as_str(), far["b"].as_str(), far["verdict"].as_str()), (Some("peg"), Some("plate"), Some("clear")));
        let bound = far["clearance_at_least_mm"].as_f64().unwrap();
        assert!(bound > 3.0 && bound <= exact, "{bound} against {exact}");
        assert!(far.get("clearance_mm").is_none());

        let fitted = asked(&doc, &mut cache, serde_json::json!({ "fit_pairs": {
            "known": bounded["between"], "exactly": { "nearest": 1, "bodies": ["peg"] } } }));
        assert_eq!(cache.measures.fitted, 3);
        assert_eq!((fitted["between"].clone(), fitted["left"].clone()), (serde_json::json!([whole["between"][2]]), serde_json::json!(0)));
    }

    /// A box standing in a cube's pocket and a box buried in its wall: each
    /// is inside the cube's box with its faces apart from the cube's, and
    /// only the first is clear of it. One point of each shell, classified,
    /// tells them apart.
    #[test]
    fn a_body_inside_another_is_never_bounded() {
        let doc = serde_json::json!({"units": "mm", "root": 8, "nodes": [
            {"op": "cuboid", "size": {"x": 30, "y": 30, "z": 30}},
            {"op": "cuboid", "size": {"x": 20, "y": 20, "z": 20}},
            {"op": "translate", "child": 1, "by": {"x": 0, "y": 0, "z": 10}},
            {"op": "difference", "base": 0, "tools": [2], "blend": 0},
            {"op": "cuboid", "size": {"x": 4, "y": 4, "z": 4}},
            {"op": "translate", "child": 4, "by": {"x": 0, "y": 0, "z": 7}},
            {"op": "cuboid", "size": {"x": 4, "y": 4, "z": 4}},
            {"op": "translate", "child": 6, "by": {"x": 12.5, "y": 0, "z": -5}},
            {"op": "bodies", "bodies": [{"name": "cube", "child": 3}, {"name": "pocketed", "child": 5}, {"name": "buried", "child": 7}]},
        ]});
        let whole = fresh(&doc);
        let pair = |reply: &serde_json::Value, b: &str| reply["between"].as_array().unwrap().iter().find(|p| p["b"] == b).cloned().unwrap();
        assert_eq!(pair(&whole, "buried")["verdict"], "interfering");
        let mut cache = BuildCache::default();
        let bounded = asked(&doc, &mut cache, serde_json::json!({ "exactly": { "nearest": 0 } }));
        assert_eq!(cache.measures.fitted, 1, "the buried box alone is measured: {bounded}");
        assert_eq!(pair(&bounded, "buried"), pair(&whole, "buried"));
        let pocketed = pair(&bounded, "pocketed")["clearance_at_least_mm"].as_f64().unwrap();
        assert_eq!(pair(&whole, "pocketed")["clearance_mm"], 5.0);
        assert!((4.99..=5.0).contains(&pocketed), "5 mm above the pocket's floor, bounded at {pocketed}");
    }

    /// An uncached request neither reads what the worker holds nor adds to it.
    #[test]
    fn an_uncached_request_leaves_the_measurements_alone() {
        let doc = three_bodies(2.0, 0);
        let mut cache = BuildCache::default();
        assert_eq!(reply(&doc, &mut cache, true), fresh(&doc));
        assert!(cache.measures.bodies.is_empty() && cache.measures.pairs.is_empty());
        reply(&doc, &mut cache, false);
        let generation = cache.measures.generation;
        assert_eq!(reply(&doc, &mut cache, true), fresh(&doc));
        assert_eq!(cache.measures.measured.len(), 3, "measured in a cache of its own");
        assert_eq!(cache.measures.generation, generation, "and the worker's is no older");
    }

    /// A body of `count` one-triangle faces, each described and bordering
    /// the next, as [`measure`] returns one: the kernel's own numbering
    /// inside the body, which [`Assembled::append`] has to shift.
    fn measured(count: usize) -> Measured {
        use crate::protocol::SurfacePlacement;
        use opencascade::mesh::{FaceRun as MeshRun, Mesh};
        let corners = 3 * count;
        let mesh = Mesh {
            vertices: (0..corners).map(|i| glam::DVec3::new(i as f64, 0.0, 0.0)).collect(),
            uvs: Vec::new(),
            face_uvs: Vec::new(),
            normals: vec![glam::DVec3::Z; corners],
            indices: (0..corners).collect(),
            faces: (0..count).map(|face| MeshRun { face, start: face, count: 1 }).collect(),
        };
        let faces = (0..count)
            .map(|face| FaceSummary {
                area_mm2: 1.0,
                centroid: [0.0; 3],
                adjacent: vec![((face + 1) % count) as u32],
                surface: SurfacePlacement { kind: "plane".into(), direction: None, radius: None },
                body: None,
                tags: Vec::new(),
                made_by: Vec::new(),
                material: None,
            })
            .collect();
        Measured {
            mesh,
            deflection_mm: crate::protocol::SHOWN_DEFLECTION_MM,
            faces,
            edges: Vec::new(),
            edge_pieces: Vec::new(),
            logical: Rc::new(Vec::new()),
            topology: Topology { faces: count, edges: 0 },
            kind: BodyKind::Solid,
            surface: None,
            mass: None,
            finished: true,
        }
    }

    /// `made_by` is read off the lineage in the shape's own face order and
    /// laid over the kernel's description of each face, so the hole's wall
    /// has to come out on the one cylinder, and a body's faces under its own
    /// root, never the node that only lists the bodies.
    #[test]
    fn a_reply_says_which_nodes_made_each_face() {
        let drilled = served(serde_json::json!({"units": "mm", "root": 3, "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 40, "z": 10}},
            {"op": "cylinder", "r": 3, "h": 20},
            {"op": "translate", "child": 1, "by": {"x": 5, "y": 0, "z": 0}},
            {"op": "difference", "base": 0, "tools": [2], "blend": 0}
        ]}));
        assert_eq!(drilled.faces.len(), 7);
        for face in &drilled.faces {
            let expected: &[u32] = if face.surface.kind == "cylinder" { &[1, 2, 3] } else { &[0, 3] };
            assert_eq!(face.made_by, [expected.to_vec()], "a {} face", face.surface.kind);
        }

        let apart = served(serde_json::json!({"units": "mm", "root": 3, "nodes": [
            {"op": "cuboid", "size": {"x": 10, "y": 10, "z": 10}},
            {"op": "sphere", "r": 4},
            {"op": "translate", "child": 1, "by": {"x": 20, "y": 0, "z": 0}},
            {"op": "bodies", "bodies": [{"name": "block", "child": 0}, {"name": "ball", "child": 2}]}
        ]}));
        assert_eq!(apart.faces.len(), 7);
        for face in &apart.faces {
            let expected: &[u32] = if face.body.as_deref() == Some("ball") { &[1, 2] } else { &[0] };
            assert_eq!(face.made_by, [expected.to_vec()], "a face of {:?}", face.body);
        }
    }

    /// Face numbers are one numbering across every body appended, references
    /// included, so `faces[run.face]` is the face whose triangles the run
    /// covers and an `adjacent` entry stays on its own body. Offset by the
    /// part's own count instead, every body after a reference body reused
    /// that body's numbers: `object2` drew as part of `object`, and a part
    /// body following a reference drew as the reference.
    #[test]
    fn face_numbers_run_on_through_reference_bodies() {
        let bodies = [("base", false, 8), ("object", true, 6), ("object2", true, 6), ("lid", false, 7)];
        let mut whole = Assembled::default();
        for (name, reference, count) in bodies {
            whole.append(Some(name), reference, measured(count));
        }
        assert_eq!(whole.topology.faces, 15, "the part's own faces leave references out");
        assert_eq!(whole.faces.len(), 27, "every body's faces are described");

        let numbers: std::collections::BTreeSet<u32> = whole.face_runs.iter().map(|run| run.face).collect();
        assert_eq!(numbers.len(), whole.face_runs.len(), "two runs name one face: {:?}", whole.face_runs);
        assert_eq!(numbers.last(), Some(&26), "the numbering ends with the last body's last face");

        let mut first = 0;
        for (span, (name, _, count)) in whole.bodies.iter().zip(bodies) {
            let triangles = span.triangle_start..span.triangle_start + span.triangle_count;
            let runs: Vec<&FaceRun> =
                whole.face_runs.iter().filter(|run| triangles.contains(&(run.start as usize))).collect();
            assert_eq!(runs.len(), count, "`{name}` has a run per face");
            for run in runs {
                let local = run.face as usize - first;
                assert!(local < count, "face {} of `{name}` is outside {first}..{}", run.face, first + count);
                let face = &whole.faces[run.face as usize];
                assert_eq!(face.body.as_deref(), Some(name), "face {} draws `{name}`'s triangles", run.face);
                let next = (first + (local + 1) % count) as u32;
                assert_eq!(face.adjacent, [next], "face {} borders the next face of `{name}`", run.face);
            }
            first += span.faces;
        }
    }

    /// Every face a run of triangles carries is described at that number, as
    /// a face of the body those triangles are and as the surface they lie on.
    /// A body of two solids, a surface and a cone after them are the cases:
    /// the description once stopped at a body's first solid, and every later
    /// face read a description further on — in `plant-shelves-v4` the chat
    /// viewer drew eight cones without faces, and a box's top as a pot.
    #[test]
    fn every_meshed_face_is_described_in_its_own_body() {
        let whole = served(serde_json::json!({"units":"mm","root":10,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"cylinder","r":2,"h":10},
            {"op":"translate","child":1,"by":{"x":20,"y":0,"z":0}},
            {"op":"translate","child":1,"by":{"x":30,"y":0,"z":0}},
            {"op":"union","children":[2,3],"blend":0},
            {"op":"surface_extrude","curve":[[40,0],{"spline":[[45,4],[50,-3]]},[55,0]],"height":10},
            {"op":"revolve","profile":[[0,-4],[5,-4],[3,4],[0,4]]},
            {"op":"translate","child":6,"by":{"x":70,"y":0,"z":0}},
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"translate","child":8,"by":{"x":90,"y":0,"z":0}},
            {"op":"bodies","bodies":[
                {"name":"block","child":0},
                {"name":"screws","child":4,"reference":true},
                {"name":"sheet","child":5},
                {"name":"pot","child":7},
                {"name":"soil","child":9}]}
        ]}));
        let names: Vec<&str> = whole.bodies.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["block", "screws", "sheet", "pot", "soil"]);
        let numbered: usize = whole.bodies.iter().map(|b| b.faces).sum();
        assert_eq!(whole.faces.len(), numbered, "a description per face number, every body's");

        let mut first = 0;
        for span in &whole.bodies {
            let own = first as u32..(first + span.faces) as u32;
            let triangles = span.triangle_start..span.triangle_start + span.triangle_count;
            let runs: Vec<&FaceRun> =
                whole.face_runs.iter().filter(|run| triangles.contains(&(run.start as usize))).collect();
            assert_eq!(runs.len(), span.faces, "`{}` has a run per face", span.name);
            for run in runs {
                let face = &whole.faces[run.face as usize];
                assert!(own.contains(&run.face), "face {} of `{}` is outside {own:?}", run.face, span.name);
                assert_eq!(face.body.as_deref(), Some(span.name.as_str()), "face {}", run.face);
                for neighbour in &face.adjacent {
                    assert!(own.contains(neighbour), "face {} borders {neighbour}, off `{}`", run.face, span.name);
                    assert!(whole.faces[*neighbour as usize].adjacent.contains(&run.face), "face {}", run.face);
                }
                // The triangles are the face described: they cover its exact
                // area, and the box around them holds its centroid — a plane's
                // lies on it, a cone's on the axis the face goes round.
                let corner = |t: u32, k: u32| {
                    let v = whole.indices[(t * 3 + k) as usize] as usize * 3;
                    let [x, y, z] = [0, 1, 2].map(|axis| whole.positions[v + axis] as f64);
                    glam::DVec3::new(x, y, z)
                };
                let mut low = glam::DVec3::splat(f64::INFINITY);
                let mut high = glam::DVec3::splat(f64::NEG_INFINITY);
                let mut area = 0.0;
                for t in run.start..run.start + run.count {
                    let [a, b, c] = [corner(t, 0), corner(t, 1), corner(t, 2)];
                    area += (b - a).cross(c - a).length() / 2.0;
                    low = low.min(a.min(b).min(c));
                    high = high.max(a.max(b).max(c));
                }
                let centroid = glam::DVec3::from_array(face.centroid);
                assert!(
                    centroid.cmpge(low - 1e-3).all() && centroid.cmple(high + 1e-3).all(),
                    "face {} of `{}` is described at {centroid}, its triangles lie in {low}..{high}",
                    run.face,
                    span.name
                );
                assert!(
                    (area - face.area_mm2).abs() < 0.01 * face.area_mm2,
                    "face {} of `{}`: triangles cover {area} mm², described {} mm²",
                    run.face,
                    span.name,
                    face.area_mm2
                );
            }
            first += span.faces;
        }
        let kinds = |body: &str| -> Vec<&str> {
            let mut kinds: Vec<&str> = whole
                .faces
                .iter()
                .filter(|f| f.body.as_deref() == Some(body))
                .map(|f| f.surface.kind.as_str())
                .collect();
            kinds.sort_unstable();
            kinds
        };
        assert_eq!(kinds("screws"), ["cylinder", "cylinder", "plane", "plane", "plane", "plane"]);
        assert_eq!(kinds("pot"), ["cone", "plane", "plane"]);
        assert_eq!(kinds("soil"), ["plane"; 6]);
    }

    /// The figures a reply reports are the B-rep's wherever its integrals
    /// hold — a sphere's to its closed form, where the mesh reads a chord
    /// short — and the mesh's on an offset face, where they have read a
    /// thickened pleat 257 % wrong (docs/GOTCHAS.md).
    #[test]
    fn a_reply_reports_the_b_rep_s_volume_except_on_a_derived_surface() {
        let sphere = served(serde_json::json!({"units":"mm","root":0,"nodes":[{"op":"sphere","r":10}]}));
        let mass = sphere.mass.expect("a sphere's faces are all elementary");
        let (volume, area) = (4.0 / 3.0 * std::f64::consts::PI * 1000.0, 4.0 * std::f64::consts::PI * 100.0);
        assert!((mass.volume_mm3.unwrap() - volume).abs() < 1e-6 * volume, "{mass:?}");
        assert!((mass.area_mm2 - area).abs() < 1e-6 * area, "{mass:?}");
        assert!(mass.centroid.iter().all(|c| c.abs() < 1e-9), "{mass:?}");

        let sheet = served(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"surface_extrude","curve":[[0,0],{"spline":[[10,4],[20,-3],[30,2]]},[40,0]],"height":20},
            {"op":"thicken","child":0,"thickness":1}
        ]}));
        assert_eq!(sheet.mass, None, "a thickened spline sheet lies on offset surfaces");
    }

    /// A line through points of its own dips under the finer mesh between
    /// them and draws dashed (docs/GOTCHAS.md, "An edge drawn from its own
    /// samples dashes on a curved face"), so every drawn point is a vertex
    /// of the mesh, while the length is still the exact curve's.
    #[test]
    fn an_edge_is_drawn_through_the_mesh_s_own_vertices() {
        let rounded = served(serde_json::json!({"units": "mm", "root": 1, "nodes": [
            {"op": "cylinder", "r": 20, "h": 10},
            {"op": "fillet", "child": 0, "radius": 3, "selector": ">Z", "expect": {"count": 1}}
        ]}));
        let vertices: std::collections::HashSet<[u32; 3]> =
            rounded.positions.chunks_exact(3).map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]).collect();
        assert_eq!(rounded.edges.len(), 3, "the base rim and the blend's two rails");
        for edge in &rounded.edges {
            assert!(edge.points.iter().all(|p| vertices.contains(&p.map(f32::to_bits))), "{} leaves the mesh", edge.id);
        }
        let rail = rounded.edges.iter().find(|edge| (edge.center[2] - 2.0).abs() < 1e-3).expect("the rail on the wall");
        let around = std::f32::consts::TAU * 20.0;
        assert!((rail.length_mm - around).abs() < 2e-3 * around, "{} mm", rail.length_mm);
    }

    /// A blend's boundaries were drawn or hidden by the blend builder's noise:
    /// docs/GOTCHAS.md, "A smooth blend drew half of its boundaries".
    #[test]
    fn a_blend_s_boundaries_are_drawn_by_how_its_faces_meet() {
        let slab = |treatment: Option<serde_json::Value>| {
            let corner = |x: f64, y: f64, along_x_first: bool| {
                let mut poles = vec![[x - x.signum() * 8.4, y], [x - x.signum() * 4.2, y], [x, y - y.signum() * 4.2], [x, y - y.signum() * 8.4]];
                if !along_x_first {
                    poles.reverse();
                }
                serde_json::json!({ "bezier": poles })
            };
            let mut nodes = vec![serde_json::json!({"op": "extrude", "height": 8, "draft": 0, "profile": [
                [-18, -20], [18, -20], corner(30.0, -20.0, true),
                [30, -8], [30, 8], corner(30.0, 20.0, false),
                [18, 20], [-18, 20], corner(-30.0, 20.0, true),
                [-30, 8], [-30, -8], corner(-30.0, -20.0, false),
            ]})];
            nodes.extend(treatment);
            served(serde_json::json!({"units": "mm", "root": nodes.len() - 1, "nodes": nodes}))
        };
        let drawn = |part: &Success| (part.edges.len(), part.edges.iter().filter(|edge| edge.tangent).count());
        let top = serde_json::json!({"op": "fillet", "child": 0, "radius": 1.5, "selector": {"at": {"z": "max"}}});
        let mut smooth = top.clone();
        smooth["recipe"] = serde_json::json!({"continuity": "curvature"});

        assert_eq!(drawn(&slab(None)), (16, 0), "both rims in eight pieces, and no line down a wall that only changes curve");
        assert_eq!(drawn(&slab(Some(top))), (24, 16), "a fillet's sixteen rails are tangent edges, and no seam crosses it");
        assert_eq!(drawn(&slab(Some(smooth))), (8, 0), "a curvature-continuous blend has no edge of its own");
    }

    fn treatment_edge_count(doc: &Doc, node: usize) -> usize {
        let part = backend::build_part(doc).unwrap();
        let body = perceive::Body::new(None, &part.shape, &part.names[0]);
        let Ok(measured) = measure(&body, "") else { panic!("the part does not measure") };
        let measured = measured.named(&body, &part.treatment_owners);
        measured.edges.iter().filter(|(_, edge)| edge.treatment_node == Some(node)).count()
    }

    #[test]
    fn final_fillet_edges_keep_their_source_node() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 20, "y": 10, "z": 8 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "selector": ">Z and >Y and |X",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        assert!(treatment_edge_count(&doc, 1) > 0);
    }

    #[test]
    fn final_corner_fillet_edges_keep_their_source_node() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 20, "y": 10, "z": 8 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "vertices": ">X and >Y and >Z",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        assert!(treatment_edge_count(&doc, 1) > 0);
    }

    #[test]
    fn final_chamfer_edges_keep_their_source_node() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 20, "y": 10, "z": 8 } },
                    {
                        "op": "chamfer",
                        "child": 0,
                        "distance": 1,
                        "selector": ">Z and >Y and |X",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        assert!(treatment_edge_count(&doc, 1) > 0);
    }

    #[test]
    fn final_hole_rim_fillet_edges_keep_their_source_node() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 7,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 8 } },
                    { "op": "cylinder", "r": 3, "h": 32 },
                    { "op": "translate", "child": 1, "by": { "x": -10, "y": -8, "z": 0 } },
                    { "op": "translate", "child": 1, "by": { "x": -10, "y": 8, "z": 0 } },
                    { "op": "translate", "child": 1, "by": { "x": 10, "y": -8, "z": 0 } },
                    { "op": "translate", "child": 1, "by": { "x": 10, "y": 8, "z": 0 } },
                    { "op": "difference", "base": 0, "tools": [2, 3, 4, 5], "blend": 0 },
                    {
                        "op": "fillet",
                        "child": 6,
                        "radius": 0.8,
                        "selector": {
                            "curve": "circle",
                            "role": "hole",
                            "adjacentTo": { "faceNormal": "+z" }
                        },
                        "expect": { "count": 4 }
                    }
                ]
            }"#,
        )
        .unwrap();

        // Source -> viewport: the intent resolves the four exact input rims.
        assert_eq!(
            backend::inspect_edge_target(&doc, 7).unwrap().edges.len(),
            4
        );
        // Viewport -> source: every selected rim produces two visible final
        // boundary curves. The inspector must preserve all eight links, not
        // merely a single sample.
        assert_eq!(treatment_edge_count(&doc, 7), 8);
    }

    fn request(doc: &Doc, fit_against: Option<&Doc>) -> Request {
        Request {
            doc: Some(doc.clone()),
            probe_step: None,
            fit_against: fit_against.cloned(),
            inspect_target: None,
            perceive: None,
            deflection: crate::protocol::SHOWN_DEFLECTION_MM,
            mesh_for: Default::default(),
            step_path: None,
            stl_path: None,
            uncached: false,
            pairs: Default::default(),
            drawing: false,
            exactly: None,
            fit_pairs: None,
        }
    }

    /// A thumbnail builds other parts between two edits of this one; were it to
    /// share the cache, two of them would age this part's subtrees out.
    #[test]
    fn an_uncached_request_leaves_the_cache_as_it_was() {
        let mut cache = BuildCache::default();
        assert!(matches!(run(request(&plate(5.0), None), &mut cache), Response::Ok(_)));
        let kept = cache.len();
        assert!(kept > 0);
        for z in [30.0, 40.0, 50.0] {
            let background = Request { uncached: true, ..request(&raised(r#"{"op": "sphere", "r": 4}"#, z), None) };
            assert!(matches!(run(background, &mut cache), Response::Ok(_)));
        }
        assert_eq!(cache.len(), kept, "the edited part's subtrees are all still there");
    }

    /// A 40 × 40 × 10 plate less a 20 mm cube raised by `z`: the plate is
    /// node 0, the cube node 1.
    fn plate(z: f64) -> Doc {
        serde_json::from_str(&format!(
            r#"{{"root": 3, "nodes": [
                {{"op": "cuboid", "size": {{"x": 40, "y": 40, "z": 10}}}},
                {{"op": "cuboid", "size": {{"x": 20, "y": 20, "z": 20}}}},
                {{"op": "translate", "child": 1, "by": {{"x": 0, "y": 0, "z": {z}}}}},
                {{"op": "difference", "base": 0, "tools": [2], "blend": 0}}
            ]}}"#
        ))
        .unwrap()
    }

    /// `shape` as node 0, raised by `z` in node 1.
    fn raised(shape: &str, z: f64) -> Doc {
        serde_json::from_str(&format!(
            r#"{{"root": 1, "nodes": [
                {shape},
                {{"op": "translate", "child": 0, "by": {{"x": 0, "y": 0, "z": {z}}}}}
            ]}}"#
        ))
        .unwrap()
    }

    fn built(doc: &Doc, cache: &mut BuildCache) -> (Vec<f32>, usize) {
        match run(request(doc, None), cache) {
            Response::Ok(built) => (built.positions, built.topology.faces),
            other => panic!("the part did not build: {other:?}"),
        }
    }

    #[test]
    fn a_fit_on_a_warm_worker_measures_the_reference_it_was_given() {
        // The block's nodes 0 and 1 share their numbers with the plate's,
        // which the plate has built at the origin.
        let part = plate(0.0);
        let block = |z: f64| raised(r#"{"op": "cuboid", "size": {"x": 19.5, "y": 19.5, "z": 30}}"#, z);
        let fit = |cache: &mut BuildCache, z: f64, pass: &str| {
            let Response::Fit(fit) = run(request(&part, Some(&block(z))), cache) else {
                panic!("the {pass} fit was not measured");
            };
            assert_eq!(fit.verdict, "clear", "{pass}: {fit:?}");
            assert!((fit.clearance_mm.unwrap() - 0.25).abs() < 1e-9, "{pass}: {fit:?}");
            assert_eq!(fit.interference_mm3, 0.0, "{pass}");
            assert_eq!(fit.part_bounds, [[-20.0, -20.0, -5.0], [20.0, 20.0, 5.0]], "{pass}");
            assert_eq!(fit.reference_bounds, [[-9.75, -9.75, z - 15.0], [9.75, 9.75, z + 15.0]], "{pass}");
        };
        let mut cache = BuildCache::default();
        built(&part, &mut cache);
        let part_only = cache.len();
        fit(&mut cache, 0.0, "cold");
        assert_eq!(cache.len(), part_only + 2, "the reference's two nodes are kept under keys of their own");
        for (z, pass) in [(0.0, "warm"), (1.0, "moved"), (0.0, "back")] {
            fit(&mut cache, z, pass);
        }
    }

    #[test]
    fn a_fit_leaves_nothing_a_later_part_can_mistake_for_its_own() {
        // The ball misses the raised plate's builds and is kept, its move (node
        // 1) at the origin, which is where the lower plate builds its node 1.
        let mut cache = BuildCache::default();
        let ball = raised(r#"{"op": "sphere", "r": 4}"#, 3.0);
        assert!(matches!(run(request(&plate(3.0), Some(&ball)), &mut cache), Response::Fit(_)));
        assert!(
            built(&plate(0.0), &mut cache) == built(&plate(0.0), &mut BuildCache::default()),
            "a part built after a fit differs from the same part built afresh"
        );
    }

    #[test]
    fn a_part_that_is_inside_out_is_refused_when_meshed_and_when_probed() {
        let doc: Doc = serde_json::from_str(
            r#"{"root": 0, "nodes": [{"op": "cuboid", "size": {"x": 10, "y": 10, "z": 10}}]}"#,
        )
        .unwrap();
        let part = backend::build_part(&doc).unwrap();
        let inside_out = part.shape.reversed();
        let body = perceive::Body::new(None, &inside_out, &part.names[0]);
        match measure(&body, "") {
            Err(Response::Error { message, .. }) => {
                assert!(message.contains("inside out") && message.contains("-1000.0 mm³"), "{message}")
            }
            _ => panic!("an inside-out cube was measured"),
        }
        let err = backend::check_finished(&inside_out, "part").unwrap_err().to_string();
        assert!(err.contains("the finished part is inside out"), "{err}");
    }

    /// A round body `pin` (radius, height, moved by) and a 30 x 20 x 6 plate
    /// with a hole of `bore` through its middle, cut again by each of `slits`
    /// (a box's size and where it is moved to), both turned `turned` degrees
    /// about x. `plate` and `pin` are what each body's entry adds to its name.
    fn pinned(bore: f64, pin: (f64, f64, [f64; 3]), slits: &[([f64; 3], [f64; 3])], turned: f64, plate: serde_json::Value, pin_is: serde_json::Value) -> serde_json::Value {
        let v3 = |[x, y, z]: [f64; 3]| serde_json::json!({"x": x, "y": y, "z": z});
        let mut nodes = vec![
            serde_json::json!({"op":"cuboid","size":{"x":30,"y":20,"z":6}}),
            serde_json::json!({"op":"cylinder","r":bore,"h":10}),
        ];
        let mut tools = vec![1];
        for (size, at) in slits {
            nodes.push(serde_json::json!({"op":"cuboid","size":v3(*size)}));
            nodes.push(serde_json::json!({"op":"translate","child":nodes.len() - 1,"by":v3(*at)}));
            tools.push(nodes.len() - 1);
        }
        nodes.push(serde_json::json!({"op":"difference","base":0,"tools":tools,"blend":0}));
        nodes.push(serde_json::json!({"op":"rotate","child":nodes.len() - 1,"axis":{"x":1,"y":0,"z":0},"degrees":turned}));
        let holed = nodes.len() - 1;
        nodes.push(serde_json::json!({"op":"cylinder","r":pin.0,"h":pin.1}));
        nodes.push(serde_json::json!({"op":"translate","child":nodes.len() - 1,"by":v3(pin.2)}));
        nodes.push(serde_json::json!({"op":"rotate","child":nodes.len() - 1,"axis":{"x":1,"y":0,"z":0},"degrees":turned}));
        let sunk = nodes.len() - 1;
        let entry = |name: &str, child: usize, more: serde_json::Value| {
            let mut entry = serde_json::json!({"name": name, "child": child});
            entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            entry
        };
        nodes.push(serde_json::json!({"op":"bodies","bodies":[entry("plate", holed, plate), entry("pin", sunk, pin_is)]}));
        serde_json::json!({"units":"mm","root":nodes.len() - 1,"nodes":nodes})
    }

    fn the_pair(doc: &serde_json::Value) -> serde_json::Value {
        let between = fresh(doc)["between"].clone();
        assert_eq!(between.as_array().map(Vec::len), Some(1), "{between}");
        between[0].clone()
    }

    fn near(got: &serde_json::Value, want: f64) -> bool {
        got.as_f64().is_some_and(|got| (got - want).abs() < 1e-9)
    }

    const DOWEL: (f64, f64, [f64; 3]) = (2.5, 10.0, [0.0, 0.0, 0.0]);
    /// 0.6 wide from the hole's middle out through the plate's edge at y = 10.
    const SLIT: ([f64; 3], [f64; 3]) = ([0.6, 12.0, 10.0], [0.0, 6.0, 0.0]);

    /// A Ø5 dowel through a Ø4.8 hole: 0.1 a side, the 6 mm of the plate
    /// long, the ring closed, and the depth the fit already measured agrees.
    #[test]
    fn a_dowel_in_a_smaller_hole_is_a_press_fit_with_both_cylinders_measured() {
        let bought = serde_json::json!({"bought": "Ø5 dowel pin"});
        let pair = the_pair(&pinned(2.4, DOWEL, &[], 0.0, serde_json::json!({}), bought.clone()));
        let fit = &pair["press_fit"];
        assert_eq!((pair["verdict"].as_str(), fit["hole"].as_str(), fit["pin"].as_str()), (Some("interfering"), Some("plate"), Some("pin")), "{pair}");
        assert!(near(&fit["bore_radius_mm"], 2.4) && near(&fit["pin_radius_mm"], 2.5) && near(&fit["interference_mm"], 0.1), "{fit}");
        assert_eq!((&fit["axis"], &fit["from_mm"], &fit["to_mm"]), (&serde_json::json!([0.0, 0.0, 1.0]), &serde_json::json!([0.0, 0.0, -3.0]), &serde_json::json!([0.0, 0.0, 3.0])), "{fit}");
        assert!(near(&fit["length_mm"], 6.0), "{fit}");
        assert_eq!((&fit["ring_closed"], &fit["axis_along_print"], &fit["seats"]), (&serde_json::json!(true), &serde_json::json!(true), &serde_json::json!(1)), "{fit}");
        let depth = pair["depth_mm"].as_f64().unwrap();
        assert!((depth - fit["interference_mm"].as_f64().unwrap()).abs() < 1e-3, "depth {depth} against {fit}");

        // Which body is listed first does not decide which holds the bore.
        let mut swapped = pinned(2.4, DOWEL, &[], 0.0, serde_json::json!({}), bought);
        let root = swapped["root"].as_u64().unwrap() as usize;
        swapped["nodes"][root]["bodies"].as_array_mut().unwrap().reverse();
        let fit = the_pair(&swapped)["press_fit"].clone();
        assert_eq!((fit["hole"].as_str(), fit["pin"].as_str(), &fit["ring_closed"]), (Some("plate"), Some("pin"), &serde_json::json!(true)), "{fit}");
    }

    /// The same plate slit 0.6 mm from the hole to its edge: the same two
    /// cylinders, and no ring round the bore.
    #[test]
    fn a_slit_from_the_hole_to_the_edge_opens_the_ring() {
        let pair = the_pair(&pinned(2.4, DOWEL, &[SLIT], 0.0, serde_json::json!({}), serde_json::json!({})));
        let fit = &pair["press_fit"];
        assert!(near(&fit["bore_radius_mm"], 2.4) && near(&fit["interference_mm"], 0.1), "{pair}");
        assert_eq!(fit["ring_closed"], false, "{fit}");

        // A keyway 1 mm into the wall leaves the plate whole round the hole.
        let keyway = ([0.6, 3.4, 10.0], [0.0, 1.7, 0.0]);
        let fit = the_pair(&pinned(2.4, DOWEL, &[keyway], 0.0, serde_json::json!({}), serde_json::json!({})))["press_fit"].clone();
        assert_eq!(fit["ring_closed"], true, "{fit}");
    }

    /// The hole on its side: layers cross the ring. Printed up along the
    /// hole they do not, and a body that is not printed has no way up.
    #[test]
    fn a_press_fit_says_whether_its_axis_runs_the_way_the_holed_body_prints() {
        let lying = |plate: serde_json::Value| the_pair(&pinned(2.4, DOWEL, &[], 90.0, plate, serde_json::json!({})))["press_fit"].clone();
        let as_drawn = lying(serde_json::json!({}));
        assert!(near(&as_drawn["axis"][1], 1.0) && near(&as_drawn["length_mm"], 6.0), "{as_drawn}");
        assert_eq!((&as_drawn["axis_along_print"], &as_drawn["ring_closed"]), (&serde_json::json!(false), &serde_json::json!(true)), "{as_drawn}");
        let stood_up = lying(serde_json::json!({"printed_up": {"x": 0, "y": -1, "z": 0}}));
        assert_eq!(stood_up["axis_along_print"], true, "{stood_up}");
        let bought = lying(serde_json::json!({"bought": "a plate"}));
        assert!(bought.get("axis_along_print").is_none(), "{bought}");

        // 15° is the angle: 14° off the way up is along it, 16° is not.
        let tilted = |degrees: f64| the_pair(&pinned(2.4, DOWEL, &[], degrees, serde_json::json!({}), serde_json::json!({})))["press_fit"]["axis_along_print"].clone();
        assert_eq!((tilted(14.0), tilted(16.0)), (serde_json::json!(true), serde_json::json!(false)));
    }

    /// A 608 bearing, a Ø22 x 7 ring with a Ø8 bore of its own, in a Ø21.8
    /// seat: its outer wall is the pin.
    #[test]
    fn a_bearing_drawn_as_a_ring_is_pressed_in_by_its_outer_wall() {
        let doc = serde_json::json!({"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":7}},
            {"op":"cylinder","r":10.9,"h":10},
            {"op":"difference","base":0,"tools":[1],"blend":0},
            {"op":"cylinder","r":11,"h":7},
            {"op":"cylinder","r":4,"h":10},
            {"op":"difference","base":3,"tools":[4],"blend":0},
            {"op":"bodies","bodies":[{"name":"bearing","child":5,"bought":"608 bearing"},{"name":"block","child":2}]}]});
        let pair = the_pair(&doc);
        let fit = &pair["press_fit"];
        assert_eq!((fit["hole"].as_str(), fit["pin"].as_str()), (Some("block"), Some("bearing")), "{pair}");
        assert!(near(&fit["bore_radius_mm"], 10.9) && near(&fit["pin_radius_mm"], 11.0) && near(&fit["interference_mm"], 0.1) && near(&fit["length_mm"], 7.0), "{fit}");
        assert_eq!((&fit["ring_closed"], &fit["axis_along_print"]), (&serde_json::json!(true), &serde_json::json!(true)), "{fit}");
        assert!((pair["depth_mm"].as_f64().unwrap() - 0.1).abs() < 1e-3, "{pair}");
    }

    /// What is refused: a pin 0.05 off the hole's axis still interferes and
    /// is no press fit, nor is a square peg, nor a pin that clears its hole.
    #[test]
    fn a_pin_off_the_axis_a_square_peg_and_a_loose_pin_are_no_press_fit() {
        let none = serde_json::json!({});
        let off_axis = the_pair(&pinned(2.4, (2.5, 10.0, [0.05, 0.0, 0.0]), &[], 0.0, none.clone(), none.clone()));
        assert_eq!((off_axis["verdict"].as_str(), off_axis.get("press_fit")), (Some("interfering"), None), "{off_axis}");

        let mut square = pinned(2.4, DOWEL, &[], 0.0, none.clone(), none.clone());
        let peg = square["nodes"].as_array().unwrap().iter().rposition(|node| node["op"] == "cylinder").unwrap();
        square["nodes"][peg] = serde_json::json!({"op":"cuboid","size":{"x":4,"y":4,"z":10}});
        let square = the_pair(&square);
        assert_eq!((square["verdict"].as_str(), square.get("press_fit")), (Some("interfering"), None), "{square}");

        let loose = the_pair(&pinned(2.4, (2.3, 10.0, [0.0, 0.0, 0.0]), &[], 0.0, none.clone(), none));
        assert_eq!((loose["verdict"].as_str(), loose.get("press_fit")), (Some("clear"), None), "{loose}");
    }

    /// Two pins of one body in two holes of another, each 0.1 a side: the
    /// seat reported is the smaller hole's, which that opens more for its size.
    #[test]
    fn of_two_seats_in_one_pair_the_bore_opened_most_is_the_one_reported() {
        let at = |x: f64| serde_json::json!({"x": x, "y": 0, "z": 0});
        let doc = serde_json::json!({"units":"mm","root":13,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":20,"z":6}},
            {"op":"cylinder","r":2.4,"h":10},
            {"op":"translate","child":1,"by":at(-10.0)},
            {"op":"cylinder","r":3.9,"h":10},
            {"op":"translate","child":3,"by":at(10.0)},
            {"op":"difference","base":0,"tools":[2,4],"blend":0},
            {"op":"cylinder","r":2.5,"h":10},
            {"op":"translate","child":6,"by":at(-10.0)},
            {"op":"cylinder","r":4,"h":10},
            {"op":"translate","child":8,"by":at(10.0)},
            {"op":"cuboid","size":{"x":30,"y":4,"z":2}},
            {"op":"translate","child":10,"by":{"x":0,"y":0,"z":6}},
            {"op":"union","children":[7,9,11],"blend":0},
            {"op":"bodies","bodies":[{"name":"plate","child":5},{"name":"pins","child":12}]}]});
        let fit = the_pair(&doc)["press_fit"].clone();
        assert!(near(&fit["bore_radius_mm"], 2.4) && near(&fit["pin_radius_mm"], 2.5), "{fit}");
        assert_eq!((&fit["seats"], &fit["from_mm"]), (&serde_json::json!(2), &serde_json::json!([-10.0, 0.0, -3.0])), "{fit}");
    }
}
