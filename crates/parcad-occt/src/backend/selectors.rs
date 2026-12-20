use super::*;

pub(in crate::backend) fn extrema(edges: &[SelectableEdge]) -> ([f64; 3], [f64; 3]) {
    extrema_of(edges.iter())
}

pub(in crate::backend) fn extrema_of<'a>(edges: impl Iterator<Item = &'a SelectableEdge>) -> ([f64; 3], [f64; 3]) {
    let mut maxima = [f64::NEG_INFINITY; 3];
    let mut minima = [f64::INFINITY; 3];
    for edge in edges {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            let component = component(edge.centre, axis);
            maxima[axis.component()] = maxima[axis.component()].max(component);
            minima[axis.component()] = minima[axis.component()].min(component);
        }
    }
    (minima, maxima)
}

pub(in crate::backend) fn vertex_extrema(vertices: &[SelectableVertex]) -> ([f64; 3], [f64; 3]) {
    let mut maxima = [f64::NEG_INFINITY; 3];
    let mut minima = [f64::INFINITY; 3];
    for vertex in vertices {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            let component = component(vertex.point, axis);
            maxima[axis.component()] = maxima[axis.component()].max(component);
            minima[axis.component()] = minima[axis.component()].min(component);
        }
    }
    (minima, maxima)
}

pub(in crate::backend) const EXTREME_TOLERANCE_MM: f64 = 1e-5;
pub(in crate::backend) const PARALLEL_TOLERANCE: f64 = 1.0 - 1e-6;

pub(in crate::backend) fn matches_extrema(
    edge: &SelectableEdge,
    query: &EdgeExtrema,
    minima: [f64; 3],
    maxima: [f64; 3],
) -> bool {
    [query.x, query.y, query.z]
        .into_iter()
        .enumerate()
        .all(|(component_index, extreme)| match extreme {
            None => true,
            Some(Extreme::Min) => {
                (edge.centre[component_index] - minima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
            Some(Extreme::Max) => {
                (edge.centre[component_index] - maxima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
        })
}

pub(in crate::backend) fn matches_vertex_extrema(
    vertex: &SelectableVertex,
    query: &EdgeExtrema,
    minima: [f64; 3],
    maxima: [f64; 3],
) -> bool {
    [query.x, query.y, query.z]
        .into_iter()
        .enumerate()
        .all(|(component_index, extreme)| match extreme {
            None => true,
            Some(Extreme::Min) => {
                (vertex.point[component_index] - minima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
            Some(Extreme::Max) => {
                (vertex.point[component_index] - maxima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
        })
}

/// An inner circular boundary has a neighbouring wall face whose outward
/// normal points back toward the circle centre. An outside cylindrical boss has
/// the opposite relation. This is the material-side fact that distinguishes a
/// hole rim from any other circle beside the same top face.
pub(in crate::backend) fn is_hole_rim(edge: &SelectableEdge) -> bool {
    let Some(circle) = edge.circle else {
        return false;
    };
    if !circle.closed {
        return false;
    }

    edge.adjacent_faces.iter().any(|face| {
        let radial = face.at - circle.centre;
        let in_plane = radial - circle.normal * radial.dot(circle.normal);
        in_plane.length_squared() > 1e-16
            && face.normal.dot(in_plane.normalize()) <= -PARALLEL_TOLERANCE
    })
}

/// A closed circular edge whose wall faces its centre: one end of a round
/// hole, or a step in one.
pub(crate) struct HoleRim {
    pub(crate) centre: DVec3,
    pub(crate) axis: DVec3,
    pub(crate) radius: f64,
}

/// Every hole rim of `shape`: the edges `role: "hole"` selects.
pub(crate) fn hole_rims(shape: &Shape) -> Result<Vec<HoleRim>> {
    Ok(selectable_edges(shape)?
        .iter()
        .filter(|edge| is_hole_rim(edge))
        .filter_map(|edge| edge.circle.as_ref())
        .map(|circle| HoleRim { centre: circle.centre, axis: circle.normal, radius: circle.radius })
        .collect())
}

pub(in crate::backend) fn select_edges(
    shape: &Shape,
    selector: &EdgeSelector,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableEdge>> {
    let edges = selectable_edges(shape)?;
    if edges.is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable edges");
    }

    let (minima, maxima) = extrema(&edges);
    let any_free = edges.iter().any(|e| e.free);

    let selected: Vec<SelectableEdge> = match selector {
        EdgeSelector::Directional(source) => {
            let terms = parse_edge_selector(source).map_err(|e| {
                anyhow::anyhow!("node {id} ({label}) has invalid edge selector {source:?}: {e}")
            })?;
            edges
                .into_iter()
                .filter(|edge| {
                    terms.iter().all(|term| match *term {
                        EdgeSelectorTerm::Parallel(axis) => {
                            edge.direction.is_some_and(|direction| {
                                direction.dot(axis_vector(axis)).abs() >= PARALLEL_TOLERANCE
                            })
                        }
                        EdgeSelectorTerm::Max(axis) => {
                            (component(edge.centre, axis) - maxima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Min(axis) => {
                            (component(edge.centre, axis) - minima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                    })
                })
                .collect()
        }
        EdgeSelector::Query(query) => {
            if query.is_empty() {
                bail!(
                    "node {id} ({label}) has an empty edge query; specify generatedBy, curve, adjacentTo, at, dihedral, parallel, longerThan, on, between, or not"
                );
            }
            query.validate().map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
            let generated_by = query
                .generated_by
                .as_deref()
                .map(|source| lineage.keys(source))
                .transpose()?;
            let not_generated_by = query
                .not
                .as_ref()
                .and_then(|not| not.generated_by.as_deref())
                .map(|source| lineage.keys(source))
                .transpose()?;
            let named = query.named_features();
            let face_tags = if named.is_empty() {
                None
            } else {
                for name in &named {
                    if !lineage.faces_by_source.contains_key(*name) {
                        let known: Vec<&str> =
                            lineage.faces_by_source.keys().map(String::as_str).collect();
                        bail!(
                            "node {id} ({label}) selector names the feature {name:?}, which has no \
                             live faces here. A tag names the faces of the node it is on; they \
                             survive booleans, fillets, chamfers and rigid motions, and a name \
                             carried into an offset, a shell or an intersection is lost there, \
                             though that node's own tag still names its result. Features with \
                             faces at this point: {}",
                            if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                        );
                    }
                }
                Some(lineage.face_tags())
            };
            select_query(
                edges,
                query,
                minima,
                maxima,
                generated_by.as_ref(),
                not_generated_by.as_ref(),
                face_tags.as_ref(),
            )
        }
    };

    if selected.is_empty() {
        if matches!(selector, EdgeSelector::Query(q) if q.role == Some(EdgeRole::Boundary)) {
            bail!(
                "node {id} ({label}) selects free edges with {{ role: \"boundary\" }}, and none matched{}. A free edge is the edge of a surface, bordered by one face; a closed solid has none",
                if any_free { " the rest of the query" } else { ": this shape has no free edge" }
            );
        }
        bail!(
            "node {id} ({label}) selector {selector} matched no edges. \
             Inspect the current B-rep edges and refine the selector, for example \
             >Z and >Y and |X or {{ curve: \"circle\", role: \"hole\", \
             adjacentTo: {{ faceNormal: \"+z\" }} }}"
        );
    }
    Ok(selected)
}

pub(in crate::backend) fn select_query(
    edges: Vec<SelectableEdge>,
    query: &EdgeQuery,
    minima: [f64; 3],
    maxima: [f64; 3],
    generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    not_generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    face_tags: Option<&HashMap<FaceKey, Vec<String>>>,
) -> Vec<SelectableEdge> {
    let kept = matches_query(&edges, query, minima, maxima, generated_by, not_generated_by, face_tags);
    edges.into_iter().zip(kept).filter(|(_, keep)| *keep).map(|(edge, _)| edge).collect()
}

/// Which of these edges the query matches, by position.
///
/// The borrowing half of [`select_query`]: a `not` is the same query machinery
/// run over the same edges, and an edge is not cloneable, so the answer is a
/// mask rather than a list.
pub(in crate::backend) fn matches_query(
    edges: &[SelectableEdge],
    query: &EdgeQuery,
    minima: [f64; 3],
    maxima: [f64; 3],
    generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    not_generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    face_tags: Option<&HashMap<FaceKey, Vec<String>>>,
) -> Vec<bool> {
    let tags_of = |face: &AdjacentFaceInfo| -> &[String] {
        face_tags
            .and_then(|tags| tags.get(&face.face_key))
            .map_or(&[], Vec::as_slice)
    };
    // Everything but the extrema first: with `on`, the extremes are the
    // feature's own, so they are measured over what survives the other terms.
    let scoped = query.on.is_some();
    let mut kept: Vec<bool> = edges
        .iter()
        .map(|edge| {
            let on_matches = query.on.as_ref().is_none_or(|names| {
                edge.adjacent_faces.iter().any(|face| {
                    tags_of(face)
                        .iter()
                        .any(|tag| names.iter().any(|name| name == tag))
                })
            });
            let between_matches = query.between.as_ref().is_none_or(|[a, b]| {
                let has = |face: &AdjacentFaceInfo, name: &str| {
                    tags_of(face).iter().any(|tag| tag == name)
                };
                edge.adjacent_faces.iter().enumerate().any(|(i, first)| {
                    edge.adjacent_faces
                        .iter()
                        .enumerate()
                        .any(|(j, second)| i != j && has(first, a) && has(second, b))
                })
            });
            on_matches && between_matches
        })
        .collect();
    // Subtracted before the extrema are taken, so `at` picks among what
    // survives: `{ at: { z: "max" }, not: { parallel: "z" } }` is the highest
    // of the edges that are left, not the highest edge if it happens to
    // survive. One level deep, so this recursion is never deeper than one.
    if let Some(not) = &query.not {
        let removed = matches_query(edges, not, minima, maxima, not_generated_by, None, face_tags);
        for (keep, remove) in kept.iter_mut().zip(removed) {
            *keep &= !remove;
        }
    }
    let (minima, maxima) = if scoped {
        let surviving: Vec<&SelectableEdge> =
            edges.iter().zip(&kept).filter(|(_, keep)| **keep).map(|(edge, _)| edge).collect();
        extrema_of(surviving.into_iter())
    } else {
        (minima, maxima)
    };
    for (edge, keep) in edges.iter().zip(kept.iter_mut()).filter(|(_, keep)| **keep) {
        let curve_matches = match query.curve {
            None => true,
            Some(CurveKind::Line) => edge.curve == EdgeCurveKind::Line,
            Some(CurveKind::Circle) => edge.curve == EdgeCurveKind::Circle,
            Some(CurveKind::Spline) => edge.curve == EdgeCurveKind::Other,
        };
        let role_matches = match query.role {
            None => true,
            Some(EdgeRole::Hole) => is_hole_rim(edge),
            Some(EdgeRole::Boundary) => edge.free,
        };
        let adjacent_matches = query.adjacent_to.is_none_or(|adjacent| {
            let wanted = axis_direction_vector(adjacent.face_normal);
            edge.adjacent_faces
                .iter()
                .any(|face| face.normal.dot(wanted) >= PARALLEL_TOLERANCE)
        });
        let extrema_matches = query
            .at
            .as_ref()
            .is_none_or(|at| matches_extrema(edge, at, minima, maxima));
        let provenance_matches = generated_by
            .is_none_or(|keys| edge.piece_keys.iter().all(|key| keys.contains(key)));
        let dihedral_matches = query
            .dihedral
            .is_none_or(|wanted| edge.dihedral == Some(wanted));
        let parallel_matches = query.parallel.is_none_or(|axis| {
            edge.direction.is_some_and(|direction| {
                direction.dot(axis_vector(axis)).abs() >= PARALLEL_TOLERANCE
            })
        });
        let length_matches = query.longer_than.is_none_or(|least| edge.length >= least);
        *keep = curve_matches
            && role_matches
            && adjacent_matches
            && extrema_matches
            && provenance_matches
            && dihedral_matches
            && parallel_matches
            && length_matches;
    }
    kept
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

pub(in crate::backend) fn select_vertices(
    shape: &Shape,
    selector: &VertexSelector,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableVertex>> {
    let vertices = selectable_vertices(shape)?;
    if vertices.is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable corner vertices");
    }
    let (minima, maxima) = vertex_extrema(&vertices);
    let selected: Vec<SelectableVertex> = match selector {
        VertexSelector::Directional(source) => {
            let terms = parse_vertex_selector(source).map_err(|e| {
                anyhow::anyhow!("node {id} ({label}) has invalid vertex selector {source:?}: {e}")
            })?;
            vertices
                .into_iter()
                .filter(|vertex| {
                    terms.iter().all(|term| match *term {
                        EdgeSelectorTerm::Max(axis) => {
                            (component(vertex.point, axis) - maxima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Min(axis) => {
                            (component(vertex.point, axis) - minima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Parallel(_) => false,
                    })
                })
                .collect()
        }
        VertexSelector::Query(VertexQuery { at }) => {
            let Some(at) = at else {
                bail!("node {id} ({label}) has an empty vertex query; specify at");
            };
            if at.is_empty() {
                bail!("node {id} ({label}) has an empty vertex query; specify at");
            }
            vertices
                .into_iter()
                .filter(|vertex| matches_vertex_extrema(vertex, at, minima, maxima))
                .collect()
        }
    };
    if selected.is_empty() {
        bail!(
            "node {id} ({label}) vertex selector {selector} matched no corner vertices. \
             Inspect the current B-rep vertices and refine the selector, for example >X and >Y and >Z"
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
    shape: &Shape,
    target: &EdgeTarget,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<ResolvedEdgeTarget> {
    match target {
        EdgeTarget::Edges { selector, expect } => {
            let selected = select_edges(shape, selector, lineage, id, label)?;
            // A tangent-continuous edge is the boundary an earlier fillet
            // left: the faces already meet without a corner, and a rolling
            // ball has nothing to build on there. It
            // was the commonest way a cosmetic pass failed, with a message
            // that named only a count. Left out unless asked for by name.
            let asked_smooth = matches!(
                selector,
                EdgeSelector::Query(query) if query.dihedral == Some(Dihedral::Smooth)
            );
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
            let selected = select_vertices(shape, vertices, id, label)?;
            if let Some(expectation) = expect {
                check_vertex_expectation(*expectation, selected.len(), vertices, id, label)?;
            }
            // What `.vertices(…).expect({ count })` counts, so the count can be pasted into it.
            let corners = selected.len();
            let mut seen = HashSet::new();
            let vertices = selected.iter().map(|vertex| vertex.point).collect();
            let edges: Vec<Edge> = selected
                .into_iter()
                .flat_map(|vertex| vertex.incident)
                .filter(|edge| {
                    describe_edge(edge.clone())
                        .is_some_and(|described| seen.insert(described.key))
                })
                .collect();
            // Each incident edge's kind, off the logical edge it is a piece of, so a corner
            // where a seam meets an outside edge carries `mixed_corners` as an edge selection does.
            let logical = selectable_edges(shape)?;
            let mut kinds: HashMap<Vec<[i64; 3]>, Option<Dihedral>> = HashMap::new();
            for edge in &edges {
                let Some(piece) = describe_edge(edge.clone()) else { continue };
                if let Some(whole) = logical.iter().find(|whole| whole.piece_keys.contains(&piece.key)) {
                    kinds.insert(whole.key.clone(), whole.dihedral);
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
            Ok(ResolvedEdgeTarget { edges, vertices, report })
        }
    }
}

/// Resolve the pre-treatment B-rep edges for one fillet or chamfer.
///
/// This intentionally rebuilds only the treatment's child. Once a fillet or
/// chamfer has run, its input edges may have been replaced, so asking the final
/// shape for `edge@…` would be a topology guess rather than an exact preview.
pub struct TargetGeometry {
    pub edges: Vec<EdgeCurve>,
    pub vertices: Vec<TargetVertex>,
    /// One instance's counts, as `.expect` and the reply's `edges` count them:
    /// `edges` above holds a curve per kernel piece, for every instance.
    pub edge_count: usize,
    pub vertex_count: usize,
    /// Tags that currently select exactly this edge set. See
    /// [`EdgeLineage::equivalent_sources`].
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
    let selected = select_edge_target(&solid.shape, target, &solid.lineage, id, label)?;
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
///
/// The treatment itself resolves its edges in its own local coordinates. The
/// preview has to apply its parent transforms afterward so a rounded part that
/// is placed or reused appears exactly where the viewport shows it.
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
///
/// A DAG node can be reused under several parents, so this is deliberately a
/// list rather than one parent walk. Geometric operations that preserve the
/// node's coordinate system simply recurse; only transforms alter the matrix.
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
            _ => {
                for child in doc.children_of(current)? {
                    visit(doc, child, target, transform, out)?;
                }
                Ok(())
            }
        }
    }

    let mut transforms = Vec::new();
    visit(
        doc,
        doc.root,
        target,
        TargetTransform::IDENTITY,
        &mut transforms,
    )?;
    if transforms.is_empty() {
        bail!("node {target} is not reachable from the document root");
    }
    Ok(transforms)
}
