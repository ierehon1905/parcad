use super::*;

pub(in crate::backend) const EXTREME_TOLERANCE_MM: f64 = 1e-5;
pub(in crate::backend) const PARALLEL_TOLERANCE: f64 = 1.0 - 1e-6;

/// The faces that wall an inner circular boundary: those whose outward normal
/// at it points back toward the circle centre. An outside cylindrical boss has
/// the opposite relation, and none.
fn hole_walls(edge: &SelectableEdge) -> impl Iterator<Item = usize> + '_ {
    edge.circle.filter(|circle| circle.closed).into_iter().flat_map(|circle| {
        edge.adjacent_faces
            .iter()
            .filter(move |face| {
                let radial = face.at - circle.centre;
                let in_plane = radial - circle.normal * radial.dot(circle.normal);
                in_plane.length_squared() > 1e-16
                    && face.normal.dot(in_plane.normalize()) <= -PARALLEL_TOLERANCE
            })
            .map(|face| face.face)
    })
}

pub(in crate::backend) fn is_hole_rim(edge: &SelectableEdge) -> bool {
    hole_walls(edge).next().is_some()
}

/// A closed circular edge whose wall faces its centre: one end of a round
/// hole, or a step in one.
pub(crate) struct HoleRim {
    pub(crate) centre: DVec3,
    pub(crate) axis: DVec3,
    pub(crate) radius: f64,
    /// The faces that wall it, by their number in the shape.
    pub(crate) walls: Vec<usize>,
}

/// Every hole rim of `shape`: the edges `role: "hole"` selects.
pub(crate) fn hole_rims(shape: &Shape) -> Result<Vec<HoleRim>> {
    Ok(selectable_edges(shape)?
        .iter()
        .filter_map(|edge| {
            let walls: Vec<usize> = hole_walls(edge).collect();
            let circle = edge.circle.as_ref().filter(|_| !walls.is_empty())?;
            Some(HoleRim { centre: circle.centre, axis: circle.normal, radius: circle.radius, walls })
        })
        .collect())
}

/// Resolve any authored [`EdgeSelector`] through `compat` -> unified `SelectorExpr`.
pub(in crate::backend) fn select_edges(
    doc: &Doc,
    shape: &Shape,
    selector: &EdgeSelector,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableEdge>> {
    let expr = compat::lower_edge_selector(selector)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
    let mut ctx = SelectorContext::new(doc, shape, lineage, id, label);
    let edge_count = ctx.ensure_edges()?.len();
    if edge_count == 0 {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable edges");
    }
    let any_free = ctx.ensure_edges()?.iter().any(|e| e.free);
    ctx.preflight(&expr)?;
    let mask = ctx.eval_mask(&expr, EntityKind::Edge)?;
    let selected = ctx.take_edges(&mask)?;

    if selected.is_empty() {
        if expr.asks_boundary() {
            bail!(
                "node {id} ({label}) selects free edges with {{ role: \"boundary\" }}, and none matched{}. \
                 A free edge is the edge of a surface, bordered by one face; a closed solid has none",
                if any_free { " the rest of the query" } else { ": this shape has no free edge" }
            );
        }
        bail!(
            "node {id} ({label}) selector {selector} matched no edges. \
             Inspect the current B-rep edges and refine the selector, for example \
             {{ facing: \"+z\", parallel: \"x\" }} or {{ curve: \"circle\", role: \"hole\", facing: \"+z\" }}"
        );
    }
    Ok(selected)
}

/// Resolve any authored [`FaceSelector`] through `compat` -> unified `SelectorExpr`.
pub(in crate::backend) fn select_faces(
    doc: &Doc,
    shape: &Shape,
    selector: &FaceSelector,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableFace>> {
    let expr = compat::lower_face_selector(selector)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
    let mut ctx = SelectorContext::new(doc, shape, lineage, id, label);
    if ctx.ensure_faces().is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable faces");
    }
    ctx.preflight(&expr)?;
    let mask = ctx.eval_mask(&expr, EntityKind::Face)?;
    let selected = ctx.take_faces(&mask);
    if selected.is_empty() {
        bail!(
            "node {id} ({label}) face selector {selector} matched no faces. \
             Inspect the current B-rep faces and refine the selector, for example \
             {{ facing: \"+z\" }} or {{ surface: \"cylinder\" }}"
        );
    }
    Ok(selected)
}

/// Resolve a [`FaceTarget`] (face selector + optional cardinality expectation).
pub(in crate::backend) fn select_face_target(
    doc: &Doc,
    shape: &Shape,
    target: &FaceTarget,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableFace>> {
    let selected = select_faces(doc, shape, &target.selector, lineage, id, label)?;
    if let Some(expectation) = target.expect {
        if let Some(failure) = expectation.failure(selected.len(), "face") {
            bail!(
                "node {id} ({label}) face selector {} {failure}. \
                 The model's topology changed; inspect the current faces and update the selector or expectation. \
                 The faces matched:{}",
                target.selector,
                list_faces(&selected, 12),
            );
        }
    }
    Ok(selected)
}

pub(in crate::backend) fn check_edge_expectation(
    expectation: EdgeExpectation,
    matched: &[SelectableEdge],
    left_out: usize,
    selector: &EdgeSelector,
    id: NodeId,
    label: &str,
) -> Result<()> {
    let actual = matched.len();
    if let Some(failure) = expectation.failure(actual, "edge") {
        let left = if left_out > 0 {
            format!(
                " ({left_out} tangent-continuous edge(s) left out: a treatment skips them \
                 unless asked with dihedral: \"smooth\")"
            )
        } else {
            String::new()
        };
        bail!(
            "node {id} ({label}) selector {selector} {failure}{left}. \
             The model's topology changed; inspect the current edges and update the selector or expectation. \
             The edges matched, shortest first:{}",
            list_edges(matched, 12),
        );
    }
    Ok(())
}

/// Resolve any authored [`VertexSelector`] through `compat` -> unified `SelectorExpr`.
pub(in crate::backend) fn select_vertices(
    doc: &Doc,
    shape: &Shape,
    selector: &VertexSelector,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableVertex>> {
    let expr = compat::lower_vertex_selector(selector)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
    let mut ctx = SelectorContext::new(doc, shape, lineage, id, label);
    if ctx.ensure_vertices()?.is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable corner vertices");
    }
    ctx.preflight(&expr)?;
    let mask = ctx.eval_mask(&expr, EntityKind::Vertex)?;
    let selected = ctx.take_vertices(&mask)?;
    if selected.is_empty() {
        bail!(
            "node {id} ({label}) vertex selector {selector} matched no corner vertices. \
             Inspect the current B-rep vertices and refine the selector, for example \
             {{ at: {{ x: \"max\", y: \"max\", z: \"max\" }} }}"
        );
    }
    Ok(selected)
}

pub(in crate::backend) fn check_vertex_expectation(
    expectation: EdgeExpectation,
    actual: usize,
    selector: &VertexSelector,
    id: NodeId,
    label: &str,
) -> Result<()> {
    if let Some(failure) = expectation.failure(actual, "vertex") {
        bail!(
            "node {id} ({label}) vertex selector {selector} {failure}. \
             The model's topology changed; inspect the current vertices and update the selector or expectation",
        );
    }
    Ok(())
}

pub(in crate::backend) fn select_edge_target(
    doc: &Doc,
    shape: &Shape,
    target: &EdgeTarget,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<ResolvedEdgeTarget> {
    match target {
        EdgeTarget::Edges { selector, expect } => {
            let expr = compat::lower_edge_selector(selector)
                .map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
            let asked_smooth = expr.asks_smooth();
            let selected = select_edges(doc, shape, selector, lineage, id, label)?;
            let (kept, smooth): (Vec<SelectableEdge>, Vec<SelectableEdge>) = selected
                .into_iter()
                .partition(|edge| asked_smooth || edge.dihedral != Some(Dihedral::Smooth));
            if kept.is_empty() {
                bail!(
                    "node {id} ({label}) selector {selector} matched {} edge(s), and every \
                     one is tangent-continuous — the boundary an earlier fillet leaves, \
                     where the faces already meet without a corner — so there is nothing \
                     to round or chamfer. Select the sharp edges \
                     instead, or ask for these with dihedral: \"smooth\". The edges, \
                     shortest first:{}",
                    smooth.len(),
                    list_edges(&smooth, 6),
                );
            }
            if let Some(expectation) = expect {
                check_edge_expectation(*expectation, &kept, smooth.len(), selector, id, label)?;
            }
            let corners = |dihedral| kept.iter().filter(|edge| edge.dihedral == Some(dihedral)).count();
            let report = TreatmentEdges {
                node: id,
                edges: kept.len(),
                convex: corners(Dihedral::Convex),
                concave: corners(Dihedral::Concave),
                before_cuts: Vec::new(),
            };
            Ok(ResolvedEdgeTarget {
                edges: kept.into_iter().flat_map(|edge| edge.edges).collect(),
                vertices: Vec::new(),
                report,
            })
        }
        EdgeTarget::Vertices { vertices, expect } => {
            let selected = select_vertices(doc, shape, vertices, lineage, id, label)?;
            if let Some(expectation) = expect {
                check_vertex_expectation(*expectation, selected.len(), vertices, id, label)?;
            }
            let corners = selected.len();
            let pts = selected.iter().map(|vertex| vertex.point).collect();
            let edges = unique_edges(selected.into_iter().flat_map(|vertex| vertex.incident).collect());
            let logical = selectable_edges(shape)?;
            let mut kinds: HashMap<usize, Option<Dihedral>> = HashMap::new();
            for edge in &edges {
                if let Some((idx, whole)) = logical
                    .iter()
                    .enumerate()
                    .find(|(_, whole)| whole.edges.iter().any(|piece| piece.identity() == edge.identity()))
                {
                    kinds.insert(idx, whole.dihedral);
                }
            }
            let kind = |wanted| kinds.values().filter(|kind| **kind == Some(wanted)).count();
            let report = TreatmentEdges {
                node: id,
                edges: corners,
                convex: kind(Dihedral::Convex),
                concave: kind(Dihedral::Concave),
                before_cuts: Vec::new(),
            };
            Ok(ResolvedEdgeTarget { edges, vertices: pts, report })
        }
    }
}

/// Resolve the pre-treatment B-rep edges for one fillet or chamfer.
pub struct TargetGeometry {
    pub edges: Vec<EdgeCurve>,
    pub vertices: Vec<TargetVertex>,
    pub edge_count: usize,
    pub vertex_count: usize,
    pub provenance: Vec<String>,
}

pub fn inspect_edge_target(doc: &Doc, id: NodeId) -> Result<TargetGeometry> {
    doc.topo_order()?;
    let node = doc.node(id)?;
    let label = node.tag.as_deref().unwrap_or("untagged");
    let (child, target) = match &node.op {
        Op::Fillet { child, target, .. } | Op::Chamfer { child, target, .. } => (child, target),
        _ => bail!("node {id} ({label}) is not a selected-edge treatment"),
    };

    let solid = build_node(doc, *child, DVec3::ZERO)?;
    let selected = select_edge_target(doc, &solid.shape, target, &solid.lineage, id, label)?;
    let transforms = target_transforms(doc, id)?;
    let several_instances = transforms.len() > 1;
    let mut edges = Vec::new();
    let mut vertices = Vec::new();
    for (instance, transform) in transforms.into_iter().enumerate() {
        for (index, edge) in selected.edges.iter().enumerate() {
            let points = edge
                .approximation_segments()
                .map(|point| transform.point(point))
                .collect();
            let Some(mut curve) = edge_curve(points) else {
                continue;
            };
            curve.id = if several_instances {
                format!("target@{id}.{instance}.{index}")
            } else {
                format!("target@{id}.{index}")
            };
            edges.push(curve);
        }
        for (index, point) in selected.vertices.iter().enumerate() {
            vertices.push(TargetVertex {
                id: if several_instances {
                    format!("target-vertex@{id}.{instance}.{index}")
                } else {
                    format!("target-vertex@{id}.{index}")
                },
                point: transform.point(*point),
            });
        }
    }
    Ok(TargetGeometry {
        edges,
        vertices,
        edge_count: selected.report.edges,
        vertex_count: selected.vertices.len(),
        provenance: solid.lineage.equivalent_sources(&selected.edges),
    })
}

/// A model-space transform accumulated from the graph root down to a node.
#[derive(Clone, Copy)]
pub(in crate::backend) struct TargetTransform {
    pub(in crate::backend) linear: DMat3,
    pub(in crate::backend) translation: DVec3,
}

impl TargetTransform {
    pub(in crate::backend) const IDENTITY: Self = Self {
        linear: DMat3::IDENTITY,
        translation: DVec3::ZERO,
    };

    pub(in crate::backend) fn after_translation(self, by: DVec3) -> Self {
        Self {
            linear: self.linear,
            translation: self.translation + self.linear * by,
        }
    }

    pub(in crate::backend) fn after_linear(self, linear: DMat3) -> Self {
        Self {
            linear: self.linear * linear,
            translation: self.translation,
        }
    }

    pub(in crate::backend) fn point(self, point: DVec3) -> [f32; 3] {
        let point = self.linear * point + self.translation;
        [point.x as f32, point.y as f32, point.z as f32]
    }
}

/// Every final-model placement of a graph node.
pub(in crate::backend) fn target_transforms(doc: &Doc, target: NodeId) -> Result<Vec<TargetTransform>> {
    fn visit(
        doc: &Doc,
        current: NodeId,
        target: NodeId,
        transform: TargetTransform,
        out: &mut Vec<TargetTransform>,
    ) -> Result<()> {
        if current == target {
            out.push(transform);
            return Ok(());
        }
        match &doc.node(current)?.op {
            Op::Translate { child, by } => visit(
                doc,
                *child,
                target,
                transform.after_translation(v(*by)),
                out,
            ),
            Op::Rotate {
                child,
                axis,
                degrees,
            } => {
                let axis = v(*axis);
                if axis.length_squared() < 1e-18 {
                    bail!("node {current} rotates about a zero-length axis");
                }
                visit(
                    doc,
                    *child,
                    target,
                    transform.after_linear(DMat3::from_axis_angle(
                        axis.normalize(),
                        degrees.to_radians(),
                    )),
                    out,
                )
            }
            Op::Scale { child, by } => visit(
                doc,
                *child,
                target,
                transform.after_linear(DMat3::from_diagonal(v(*by))),
                out,
            ),
            Op::Place { child, target: frame_target, anchor } => {
                let (rot, shift) = place_rigid_for_node(doc, current, *child, frame_target, anchor)?;
                visit(
                    doc,
                    *child,
                    target,
                    transform.after_translation(shift).after_linear(rot),
                    out,
                )
            }
            _ => {
                for child in doc.geometry_children_of(current)? {
                    visit(doc, child, target, transform, out)?;
                }
                Ok(())
            }
        }
    }

    let mut transforms = Vec::new();
    visit(doc, doc.root, target, TargetTransform::IDENTITY, &mut transforms)?;
    if transforms.is_empty() {
        bail!("node {target} is not reachable from the document root");
    }
    Ok(transforms)
}
