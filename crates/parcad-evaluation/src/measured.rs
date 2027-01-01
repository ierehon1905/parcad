//! An evaluation put together: what the welded mesh measures, kept apart from
//! the kernel's exact figures laid over it as they arrive.

use crate::{
    describe, round_mm, round_point, selector_names, tag_extents, BodyFit, BodyReport, Evaluated, EvaluationSnapshot, WallRange,
};
use parcad_core::{graph::Doc, mesh::Tessellation};
use serde::Serialize;

/// Welded mesh measurements of a [`parcad_occt::Success`] that depend only on
/// its triangle buffers and body spans, independent of the exact B-rep figures
/// (`s.mass`, `BodySpan::mass`) and pairwise fits (`s.between`).
///
/// Computed once per build and kept beside it on `service::Build`, so warm
/// cache hits, `finished()`, and every `measure_next` step overlay updated
/// exact mass, pairs, tags and verdicts without re-welding the triangles.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct MeshMeasures {
    bounds: parcad_core::measure::Aabb,
    mesh_mass: parcad_core::measure::MassProperties,
    surface_centroid: Option<[f64; 3]>,
    mesh: parcad_core::mesh::MeshStats,
    stands_on: Option<parcad_core::mesh::BedContact>,
    bodies: Vec<parcad_occt::BodyMeshStats>,
}

impl MeshMeasures {
    /// Overlay `s`'s exact B-rep mass onto these cached mesh measurements
    /// without re-welding the triangles.
    pub fn part_report(&self, doc: &Doc, s: &parcad_occt::Success) -> Result<parcad_core::PartReport, String> {
        let (mass, mass_from_mesh) =
            parcad_occt::protocol::mass_or(s.mass.as_ref(), self.mesh_mass.clone());
        Ok(parcad_core::PartReport {
            units: doc.units.clone(),
            bounds: self.bounds,
            size: self.bounds.size(),
            framing_bounds: parcad_core::measure::bounds(doc).map_err(|e| format!("{e:#}"))?,
            mass,
            mass_from_mesh,
            mesh: self.mesh.clone(),
            stands_on: self.stands_on.clone(),
            tags: selector_names(doc),
            live_nodes: doc.topo_order().map_err(|e| format!("{e:#}"))?.len(),
            total_nodes: doc.nodes.len(),
        })
    }

    /// Per-body reports and pairwise fits from these cached mesh measurements
    /// plus the latest exact masses and fits on `s`.
    pub fn body_reports(&self, s: &parcad_occt::Success) -> (Vec<BodyReport>, Vec<BodyFit>) {
        (
            self.bodies
                .iter()
                .filter_map(|stats| {
                    let span = s.bodies.get(stats.index)?;
                    let measured = stats.with_exact(span);
                    Some(BodyReport::of(
                        &measured,
                        s.surfaces
                            .iter()
                            .find(|m| m.body.as_deref() == Some(measured.name.as_str())),
                    ))
                })
                .collect(),
            if s.pairs_left == 0 {
                s.between.iter().map(|fit| BodyFit::from(fit).with_loosest(&s.loosest)).collect()
            } else {
                Vec::new()
            },
        )
    }
}

/// Weld `s`'s mesh once and measure it, whole and body by body.
pub fn measure_mesh(s: &parcad_occt::Success) -> Result<MeshMeasures, String> {
    let (whole, bodies) = parcad_core::par::both(|| welded(s).map(|(_, whole)| whole), || parcad_occt::measure_body_stats(s));
    Ok(MeshMeasures { bodies, ..whole? })
}

/// Measure a B-rep result off its welded mesh, and hand back that surface.
///
/// Worth doing even though OCCT can report its own mass properties: running the
/// kernel's mesh through our own watertightness check is an independent test of
/// the thing we actually hand to a printer. A B-rep can be valid and still
/// tessellate into a mesh with holes.
pub fn measure_brep(doc: &Doc, s: &parcad_occt::Success) -> Result<(parcad_core::PartReport, Tessellation), String> {
    let (tess, whole) = welded(s)?;
    Ok((whole.part_report(doc, s)?, tess))
}

/// The part's surface and what it measures as one, its bodies not yet told apart.
fn welded(s: &parcad_occt::Success) -> Result<(Tessellation, MeshMeasures), String> {
    // The part's mesh only: a reference body is drawn beside the part and is
    // in no measurement of it and no file.
    let (vertices, triangles) = s.part_mesh();

    // Weld before measuring. OCCT triangulates face by face, so every shared
    // edge arrives as two coincident copies of its vertices; the surface has no
    // gap but the index graph does, and an unwelded check calls a perfectly
    // closed solid non-manifold.
    let tess = Tessellation {
        vertices,
        triangles,
        // Not a grid spacing here but a deflection bound: the furthest a
        // triangle may sit from the true surface. Same role, better guarantee.
        resolution_mm: s.deflection_mm,
    }
    .welded();
    let bounds = parcad_core::measure::Aabb::from_points(&tess.vertices)
        .ok_or_else(|| "the kernel returned a mesh with no vertices".to_string())?;
    let surface_centroid = (s.bodies.is_empty() && !s.kind.is_solid()).then(|| {
        let c = parcad_core::measure::area_centroid(&tess.vertices, &tess.triangles);
        [c.x, c.y, c.z]
    });
    let whole = MeshMeasures {
        bounds,
        mesh_mass: parcad_core::measure::mass_properties(&tess.vertices, &tess.triangles),
        surface_centroid,
        mesh: tess.stats(),
        stands_on: tess.bed_contact(),
        bodies: Vec::new(),
    };
    Ok((tess, whole))
}

/// The evaluation of a built part: measured, described and ready to draw.
///
/// `wall_ms` is what the build took as the caller saw it, and `reused` whether
/// it came from a build already made for the same graph.
pub fn evaluated(
    doc: &Doc,
    s: &parcad_occt::Success,
    wall_ms: u64,
    reused: bool,
) -> Result<Evaluated, String> {
    let measures = measure_mesh(s)?;
    evaluated_with(doc, s, &measures, wall_ms, reused)
}

/// [`evaluated`] reusing cached [`MeshMeasures`] for `s`'s triangles.
pub fn evaluated_with(
    doc: &Doc,
    s: &parcad_occt::Success,
    measures: &MeshMeasures,
    wall_ms: u64,
    reused: bool,
) -> Result<Evaluated, String> {
    let (snapshot, bounds) = described_with(doc, s, measures, wall_ms, reused)?;
    Ok(Evaluated {
        bounds,
        reference_bodies: s.reference_bodies().iter().map(|b| b.to_string()).collect(),
        snapshot,
        positions: s.positions.clone(),
        normals: s.normals.clone(),
        indices: s.indices.clone(),
        face_runs: s.face_runs.clone(),
        faces: s.faces.clone(),
        edges: s.edges.clone(),
        triangle_bodies: parcad_occt::drawing::TriangleOwners::of(s).bodies,
        body_names: s.bodies.iter().map(|body| body.name.clone()).collect(),
        measuring: Vec::new(),
    })
}

/// [`evaluated`]'s snapshot alone, for a caller that has drawn the mesh already.
pub fn snapshot(doc: &Doc, s: &parcad_occt::Success, wall_ms: u64, reused: bool) -> Result<EvaluationSnapshot, String> {
    let measures = measure_mesh(s)?;
    snapshot_with(doc, s, &measures, wall_ms, reused)
}

/// [`snapshot`] reusing cached [`MeshMeasures`] for `s`'s triangles.
pub fn snapshot_with(
    doc: &Doc,
    s: &parcad_occt::Success,
    measures: &MeshMeasures,
    wall_ms: u64,
    reused: bool,
) -> Result<EvaluationSnapshot, String> {
    Ok(described_with(doc, s, measures, wall_ms, reused)?.0)
}

fn described_with(
    doc: &Doc,
    s: &parcad_occt::Success,
    measures: &MeshMeasures,
    wall_ms: u64,
    reused: bool,
) -> Result<(EvaluationSnapshot, parcad_core::measure::Aabb), String> {
    let report = measures.part_report(doc, s)?;
    let mut snapshot = describe(doc, &report, s, measures.body_reports(s), tag_extents(doc, s), wall_ms);
    if snapshot.kind != "solid" && s.bodies.is_empty() {
        let c = match &s.mass {
            Some(exact) => exact.centroid,
            None => measures.surface_centroid.unwrap_or([0.0; 3]),
        };
        snapshot.centroid = round_point(c);
    }
    snapshot.reused_build = reused;
    snapshot.deviation_mm = s.deviation_mm.map(round_mm);
    if let Some(bound) = doc.stated_curve_bound() {
        // A bound rounds up, never down: 0.00004 mm must not read as 0.
        snapshot.curve_bound_mm = Some((bound.mm * 1e6).ceil() / 1e6);
        snapshot.curve_bound = Some(if bound.certified { "certified" } else { "estimated" });
    }
    snapshot.loft_wall_mm = s.loft_wall_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.facet_sag_mm = s.facet_sag_mm.map(round_mm);
    snapshot.thickened_mm = s.thickened_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.offset_mm = s.offset_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.patch_gap_mm = s.patch_gap_mm.map(|d| (d * 1e6).ceil() / 1e6);
    // An error bound rounds up: a step of 1e-15 must not read as none.
    snapshot.curvature_jump_per_mm = s.curvature_jump_per_mm.map(|d| (d * 1e6).ceil() / 1e6);
    Ok((snapshot, report.bounds))
}
