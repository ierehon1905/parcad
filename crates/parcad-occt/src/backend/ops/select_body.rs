//! Kernel lowering for [`Op::SelectBody`] (`shape.piece(query)`).

use crate::backend::*;
use parcad_core::select_body::{BodySelector, BodySize};
use parcad_core::selectors::SelectorFrameRef;

const PIECE_TIE_MM: f64 = 1e-3;
const PIECE_VOL_REL_TOL: f64 = 1e-4;
const PIECE_VOL_ABS_TOL: f64 = 1e-3;

struct PieceCandidate {
    shape: Shape,
    /// Centroid in the node's own coordinate system (with outer `offset` removed).
    centre: DVec3,
    volume: f64,
}

fn measure_piece(solid: Shape, offset: DVec3) -> PieceCandidate {
    let (signed_vol, com) = solid.volume_properties();
    let (volume, world_centre) = if signed_vol.is_finite() && signed_vol.abs() > 1e-12 && com.is_finite() {
        (signed_vol.abs(), com)
    } else if let Some((lo, hi)) = solid.bounds_optimal() {
        (signed_vol.abs(), (lo + hi) * 0.5)
    } else {
        let (lo, hi) = bbox(&solid);
        (signed_vol.abs(), (lo + hi) * 0.5)
    };
    PieceCandidate {
        shape: solid,
        centre: world_centre - offset,
        volume,
    }
}

fn describe_pieces(pieces: &[&PieceCandidate]) -> String {
    pieces
        .iter()
        .map(|p| {
            let c = p.centre;
            format!(
                "({:.2}, {:.2}, {:.2}) {:.1} mm³",
                c.x, c.y, c.z, p.volume
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(in crate::backend) fn lower_select_body(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: NodeId,
    selector: &BodySelector,
) -> Result<BuiltShape> {
    selector
        .validate()
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    let whole = build_node(doc, child, offset)?;
    surfaces::require_solid(doc, id, label, "selects a piece of", child, &whole)?;
    breadcrumb(&format!("select piece from node {child} for node {id} ({label})"));

    let solids = whole.shape.solids();
    if solids.is_empty() {
        bail!(
            "node {id} ({label}) selects a piece from node {child}, which contains no solid pieces"
        );
    }
    if solids.len() == 1 {
        bail!(
            "node {id} ({label}) asks for one piece with .piece(...), and node {child} is already a single solid; \
             use the shape as it is without .piece()"
        );
    }

    let mut pieces: Vec<PieceCandidate> = solids
        .into_iter()
        .map(|s| measure_piece(s, offset))
        .collect();
    let mut surviving: Vec<usize> = (0..pieces.len()).collect();

    // 1. Directional extremum (`at`, scoped by `in` for cardinal directions).
    if let Some(at_ref) = &selector.at {
        let scoped = at_ref.scoped_in(selector.in_frame.as_ref());
        let dir = resolve_direction_ref(doc, &scoped, id, label)?;
        let best = surviving
            .iter()
            .map(|&i| pieces[i].centre.dot(dir))
            .fold(f64::NEG_INFINITY, f64::max);
        surviving.retain(|&i| (pieces[i].centre.dot(dir) - best).abs() <= PIECE_TIE_MM);
    }

    // 2. Proximity to `nearest` (in world mm, or local to `in` when provided).
    if let Some(point) = selector.nearest {
        let target = match &selector.in_frame {
            Some(SelectorFrameRef::Literal(sf)) => DVec3::from_array(sf.world_point(point)),
            Some(SelectorFrameRef::Ref(fref)) => {
                let rf = resolve_frame(doc, fref, id, label)?;
                rf.origin + rf.x * point[0] + rf.y * point[1] + rf.z * point[2]
            }
            None => DVec3::from_array(point),
        };
        let best = surviving
            .iter()
            .map(|&i| pieces[i].centre.distance(target))
            .fold(f64::INFINITY, f64::min);
        surviving.retain(|&i| pieces[i].centre.distance(target) <= best + PIECE_TIE_MM);
    }

    // 3. Volume selection (`size`: "largest" | "smallest").
    if let Some(size) = selector.size {
        let best = match size {
            BodySize::Largest => surviving
                .iter()
                .map(|&i| pieces[i].volume)
                .fold(f64::NEG_INFINITY, f64::max),
            BodySize::Smallest => surviving
                .iter()
                .map(|&i| pieces[i].volume)
                .fold(f64::INFINITY, f64::min),
        };
        let tol = PIECE_VOL_ABS_TOL + PIECE_VOL_REL_TOL * best.abs();
        surviving.retain(|&i| (pieces[i].volume - best).abs() <= tol);
    }

    if surviving.is_empty() {
        let all: Vec<&PieceCandidate> = pieces.iter().collect();
        bail!(
            "node {id} ({label}) piece selector matched 0 of {} pieces ({}). \
             Check the direction, frame, or coordinates.",
            pieces.len(),
            describe_pieces(&all)
        );
    }
    if surviving.len() > 1 {
        let tied: Vec<&PieceCandidate> = surviving.iter().map(|&i| &pieces[i]).collect();
        bail!(
            "node {id} ({label}) piece selector tied ambiguously across {} of {} pieces: {}. \
             Narrow the query by combining at, size (\"largest\" | \"smallest\"), or nearest ([x, y, z]).",
            tied.len(),
            pieces.len(),
            describe_pieces(&tied)
        );
    }

    let shape = pieces.swap_remove(surviving[0]).shape;
    let lineage = whole.lineage.restricted_to(&shape);
    Ok(BuiltShape {
        shape,
        lineage,
        features: whole.features,
        collisions: whole.collisions,
        frame: KernelAnchor::at(offset),
        anchors: KernelAnchors::default(),
        group: None,
    }
    .named(node.tag.as_deref()))
}
