use super::*;

/// A kernel edge plus the geometry the selector language can reason about.
///
/// This is intentionally computed from the real edge, not from the viewport
/// mesh: selectors must keep meaning the same when tessellation tolerance or
/// display resolution changes.
pub(crate) struct SelectableEdge {
    /// The kernel edges this edge is made of, more than one where a hidden
    /// seam or split cut one curve; see [`logical_edges`].
    pub(crate) edges: Vec<Edge>,
    /// Each kernel edge's own key, as lineage records them.
    pub(in crate::backend) piece_keys: Vec<Vec<[i64; 3]>>,
    /// Where the edge starts and ends, one point for a closed curve.
    pub(crate) ends: [DVec3; 2],
    pub(crate) centre: DVec3,
    pub(crate) direction: Option<DVec3>,
    pub(crate) curve: EdgeCurveKind,
    pub(crate) circle: Option<CircleInfo>,
    pub(crate) adjacent_faces: Vec<AdjacentFaceInfo>,
    /// Along the curve's own parameter direction at its first point; a face
    /// that traverses the edge backwards negates it.
    pub(in crate::backend) start_tangent: DVec3,
    /// Along the sampled curve, in mm.
    pub(crate) length: f64,
    /// How the two faces meet here, once the adjacent faces are known.
    pub(crate) dihedral: Option<Dihedral>,
    /// The turn between the two outward normals, in degrees: 0 is flat, 90 a
    /// box edge, whichever way it turns.
    pub(crate) angle_deg: f64,
    /// A direction-independent key. OCCT's explorer can visit the same edge
    /// through both adjacent faces; a fillet builder must receive it once.
    pub(in crate::backend) key: Vec<[i64; 3]>,
    /// Bordered by one face only: the edge of a surface.
    pub(in crate::backend) free: bool,
}

/// A B-rep vertex represented by its exact incident edges.
///
/// The wrapped OCCT API accepts 3D fillet/chamfer contours by edge, not by
/// vertex. A vertex target therefore keeps its authored corner identity through
/// selection, then expands to this set immediately before the exact operation.
pub(in crate::backend) struct SelectableVertex {
    pub(in crate::backend) point: DVec3,
    pub(in crate::backend) incident: Vec<Edge>,
}

/// A semantic treatment target resolved against one pre-treatment B-rep.
///
/// Vertex targets expand to exact incident edges for OCCT, while retaining the
/// selected corner positions for the editor's source-to-viewport preview.
pub(in crate::backend) struct ResolvedEdgeTarget {
    pub(in crate::backend) edges: Vec<Edge>,
    pub(in crate::backend) vertices: Vec<DVec3>,
    /// What a reply reports beside the treatment.
    pub(in crate::backend) report: TreatmentEdges,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) enum EdgeCurveKind {
    Line,
    Circle,
    Other,
}

/// The geometry we need to distinguish an inner circular loop from an outside
/// circular edge. The circle is fitted only from samples of the B-rep curve.
#[derive(Clone, Copy)]
pub(crate) struct CircleInfo {
    pub(crate) centre: DVec3,
    pub(crate) normal: DVec3,
    pub(crate) radius: f64,
    pub(crate) closed: bool,
}

#[derive(Clone)]
pub(crate) struct AdjacentFaceInfo {
    pub(crate) normal: DVec3,
    /// A point on both the edge and this face, at which `normal` was measured.
    pub(crate) at: DVec3,
    /// The edge's direction of travel in this face's wire, at `at`. With the
    /// outward normal it says which side of the edge the face lies on:
    /// `normal × along` points into the face.
    pub(crate) along: DVec3,
    /// Which face this is, by its boundary: see [`face_key`].
    pub(in crate::backend) face_key: FaceKey,
    /// And by its place in the shape's own face order.
    pub(crate) face: usize,
}

/// A face named by the sorted keys of its edges. Faces are matched across
/// operations by geometry, like edges, so a tracked face still finds itself
/// after a transform has copied it; two faces of one valid solid never share
/// a whole boundary.
pub(crate) type FaceKey = Vec<Vec<[i64; 3]>>;

pub(crate) fn face_key(face: &Face) -> FaceKey {
    let mut keys: Vec<Vec<[i64; 3]>> = face
        .edges()
        .filter_map(|edge| describe_edge(edge).map(|described| described.key))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Two faces within a degree of each other are one surface as far as a
/// rolling ball is concerned.
pub(in crate::backend) const SMOOTH_COS: f64 = 0.999_847_7;

impl SelectableEdge {
    /// Read the dihedral angle off the two adjacent faces. The material lies
    /// on the inside of both outward normals; stepping into the first face
    /// and asking whether that lands behind the second face's plane tells an
    /// outside corner from an inside one.
    pub(in crate::backend) fn classify(&mut self) {
        let [a, b] = match self.adjacent_faces.as_slice() {
            [a, b] => [a, b],
            _ => return,
        };
        let cos = a.normal.dot(b.normal).clamp(-1.0, 1.0);
        self.angle_deg = cos.acos().to_degrees();
        self.dihedral = Some(if cos >= SMOOTH_COS {
            Dihedral::Smooth
        } else if a.normal.cross(a.along).dot(b.normal) < 0.0 {
            Dihedral::Convex
        } else {
            Dihedral::Concave
        });
    }
}

/// A few edges, shortest first, the way a person would point at them: where,
/// how long, straight or not, and what kind of corner. For the messages that
/// used to say only how many.
pub(in crate::backend) fn list_edges(edges: &[SelectableEdge], limit: usize) -> String {
    let mut sorted: Vec<&SelectableEdge> = edges.iter().collect();
    sorted.sort_by(|a, b| a.length.total_cmp(&b.length));
    let mut out = String::new();
    for edge in sorted.iter().take(limit) {
        let kind = match edge.curve {
            EdgeCurveKind::Line => "line",
            EdgeCurveKind::Circle => "arc",
            EdgeCurveKind::Other => "curve",
        };
        let corner = match edge.dihedral {
            Some(Dihedral::Convex) => format!("convex {:.0}°", edge.angle_deg),
            Some(Dihedral::Concave) => format!("concave {:.0}°", edge.angle_deg),
            Some(Dihedral::Smooth) => "smooth, tangent-continuous".to_owned(),
            None if edge.free => "a free edge, bordered by one face".to_owned(),
            None => "corner not measured".to_owned(),
        };
        out.push_str(&format!(
            "\n  {:.2} mm {kind} at ({:.2}, {:.2}, {:.2}), {corner}",
            edge.length, edge.centre.x, edge.centre.y, edge.centre.z
        ));
    }
    if edges.len() > limit {
        out.push_str(&format!("\n  … and {} more", edges.len() - limit));
    }
    out
}

/// The same listing for edges already handed to a builder, described against
/// the shape they came from. Only computed on a failure.
pub(in crate::backend) fn selection_listing(shape: &Shape, edges: &[Edge]) -> String {
    let keys: HashSet<Vec<[i64; 3]>> = edges
        .iter()
        .filter_map(|edge| describe_edge(edge.clone()).map(|described| described.key))
        .collect();
    match selectable_edges(shape) {
        Ok(edges) => {
            let described: Vec<SelectableEdge> = edges
                .into_iter()
                .filter(|edge| edge.piece_keys.iter().any(|key| keys.contains(key)))
                .collect();
            format!(" The edges, shortest first:{}", list_edges(&described, 6))
        }
        Err(e) => format!(" The edges could not be listed: {e}"),
    }
}

pub(in crate::backend) fn axis_vector(axis: Axis) -> DVec3 {
    match axis {
        Axis::X => DVec3::X,
        Axis::Y => DVec3::Y,
        Axis::Z => DVec3::Z,
    }
}

pub(in crate::backend) fn axis_direction_vector(direction: AxisDirection) -> DVec3 {
    match direction {
        AxisDirection::PosX => DVec3::X,
        AxisDirection::NegX => DVec3::NEG_X,
        AxisDirection::PosY => DVec3::Y,
        AxisDirection::NegY => DVec3::NEG_Y,
        AxisDirection::PosZ => DVec3::Z,
        AxisDirection::NegZ => DVec3::NEG_Z,
    }
}

pub(in crate::backend) fn component(v: DVec3, axis: Axis) -> f64 {
    match axis {
        Axis::X => v.x,
        Axis::Y => v.y,
        Axis::Z => v.z,
    }
}

pub(in crate::backend) fn describe_edge(edge: Edge) -> Option<SelectableEdge> {
    let points: Vec<DVec3> = edge.approximation_segments().collect();
    describe_samples(&points, vec![edge])
}

pub(in crate::backend) fn describe_samples(points: &[DVec3], edges: Vec<Edge>) -> Option<SelectableEdge> {
    let (start, end) = (*points.first()?, *points.last()?);
    let key = edge_key(points);
    let circle = is_circular(points);
    let length: f64 = points.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let start_tangent = points
        .windows(2)
        .map(|w| w[1] - w[0])
        .find(|step| step.length_squared() > 1e-16)
        .map_or(DVec3::X, |step| step.normalize());
    let chord = end - start;
    if chord.length_squared() < 1e-16 {
        // A closed curve such as a circular rim has no one direction, but can
        // still be selected by its centre with >X, <Y, and so on.
        return Some(SelectableEdge {
            piece_keys: vec![key.clone()],
            edges,
            ends: [start, end],
            centre: circle.as_ref().map_or_else(
                || points.iter().copied().sum::<DVec3>() / points.len() as f64,
                |c| c.centre,
            ),
            direction: None,
            curve: if circle.is_some() {
                EdgeCurveKind::Circle
            } else {
                EdgeCurveKind::Other
            },
            circle,
            adjacent_faces: Vec::new(),
            start_tangent,
            length,
            dihedral: None,
            angle_deg: 0.0,
            key,
            free: false,
        });
    }

    // Approximation emits two points for a line. Keep the slightly more
    // defensive collinearity check so a future change in that sampler cannot
    // accidentally call an arc "parallel to X".
    let direction = chord.normalize();
    let line_tolerance = chord.length() * 1e-6;
    let straight = points
        .iter()
        .all(|p| ((*p - start).cross(chord)).length() <= line_tolerance);

    Some(SelectableEdge {
        piece_keys: vec![key.clone()],
        edges,
        ends: [start, end],
        centre: points.iter().copied().sum::<DVec3>() / points.len() as f64,
        direction: straight.then_some(direction),
        curve: if straight {
            EdgeCurveKind::Line
        } else if circle.is_some() {
            EdgeCurveKind::Circle
        } else {
            EdgeCurveKind::Other
        },
        circle,
        adjacent_faces: Vec::new(),
        start_tangent,
        length,
        dihedral: None,
        angle_deg: 0.0,
        key,
        free: false,
    })
}

/// Recognise circles and circular arcs from samples of the B-rep curve.
///
/// The wrapper does not expose OCCT's curve enum. Fitting against the kernel's
/// own tangential-deflection samples still distinguishes the cases that matter
/// to selection (hole rims and round fillets) without consulting display mesh
/// triangles. A non-circular spline has to satisfy one plane and one radius at
/// every sample to be admitted.
pub(in crate::backend) fn is_circular(points: &[DVec3]) -> Option<CircleInfo> {
    if points.len() < 4 {
        return None;
    }
    let a = points[0];
    let b = points[points.len() / 3];
    let c = points[(points.len() * 2) / 3];
    let u = b - a;
    let v = c - a;
    let normal = u.cross(v);
    let denominator = 2.0 * normal.length_squared();
    if denominator < 1e-18 {
        return None;
    }
    let centre = a
        + (v.cross(normal) * u.length_squared() + normal.cross(u) * v.length_squared())
            / denominator;
    let radius = (a - centre).length();
    if radius < 1e-8 {
        return None;
    }
    let unit_normal = normal.normalize();
    let tolerance = (radius * 1e-4).max(1e-5);
    points
        .iter()
        .all(|point| {
            ((*point - centre).length() - radius).abs() <= tolerance
                && ((*point - a).dot(unit_normal)).abs() <= tolerance
        })
        .then_some(CircleInfo {
            centre,
            normal: unit_normal,
            radius,
            closed: (points[0] - points[points.len() - 1]).length() <= tolerance,
        })
}

pub(in crate::backend) fn edge_key(points: &[DVec3]) -> Vec<[i64; 3]> {
    let forward: Vec<[i64; 3]> = points
        .iter()
        .map(|p| {
            [
                (p.x * 1000.0).round() as i64,
                (p.y * 1000.0).round() as i64,
                (p.z * 1000.0).round() as i64,
            ]
        })
        .collect();
    let backward: Vec<[i64; 3]> = forward.iter().rev().copied().collect();
    forward.min(backward)
}

/// Resolve an authored selector against the *current* exact shape.
///
/// Terms use the whole incoming edge set as their reference. Thus `>Z and >Y`
/// means "at the global top and global positive-Y extreme", independent of the
/// spelling order, rather than a fragile sequence of filters. A selection that
/// becomes empty after an edit refuses with the selector in the error; it never
/// falls back to an edge index.
pub(crate) fn selectable_edges(shape: &Shape) -> Result<Vec<SelectableEdge>> {
    Ok(edges_shown_and_split(shape, false)?.0)
}

/// [`selectable_edges`], and with `splits` the kernel edges it leaves out
/// between two faces: a curvature-continuous blend meets a flat with no
/// change of bend, so no one counts an edge there, and whoever reads which
/// faces a blend joins still has to cross it.
pub(crate) fn edges_shown_and_split(shape: &Shape, splits: bool) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_shown_and_split_of(shape, splits, &logical_edges(shape)?)
}

/// [`edges_shown_and_split`] with the shape's [`logical_edges`] already in hand.
pub(crate) fn edges_shown_and_split_of(
    shape: &Shape,
    splits: bool,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_with_faces(shape, splits, faces_by_edge(shape), logical)
}

/// Every kernel edge's faces, by the edge's key: one record for each face
/// whose boundary holds the edge.
pub(in crate::backend) fn faces_by_edge(shape: &Shape) -> HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>> {
    let mut adjacent_faces: HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>> = HashMap::new();
    for (index, face) in shape.faces().enumerate() {
        let key = face_key(&face);
        let mut normals = face.normals();
        for edge in face.edges() {
            // `normal_at_center` is not defined for every curved OCCT face.
            // This point is on both the face and its edge, so it is also the
            // right normal for an edge-to-face relationship.
            let at = edge.start_point();
            let normal = normals.at(at);
            if normal.length_squared() < 1e-16 {
                continue;
            }
            let reversed = edge.is_reversed();
            let Some(edge) = describe_edge(edge) else {
                continue;
            };
            adjacent_faces
                .entry(edge.key)
                .or_default()
                .push(AdjacentFaceInfo {
                    normal: normal.normalize(),
                    at,
                    along: if reversed { -edge.start_tangent } else { edge.start_tangent },
                    face_key: key.clone(),
                    face: index,
                });
        }
    }
    adjacent_faces
}

/// The rest of [`edges_shown_and_split`], split from the face walk above it.
pub(in crate::backend) fn edges_with_faces(
    shape: &Shape,
    splits: bool,
    adjacent_faces: HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>>,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    let free: HashSet<Vec<[i64; 3]>> = shape
        .free_edges()
        .map(|edges| edges.edges().filter_map(|e| describe_edge(e).map(|d| d.key)).collect())
        .unwrap_or_default();
    let shown: Vec<SelectableEdge> = logical
        .iter()
        .filter_map(|logical| {
            let mut pieces: Vec<SelectableEdge> = logical
                .pieces
                .iter()
                .filter_map(|edge| describe_edge(edge.clone()))
                .map(|mut piece| {
                    piece.free = free.contains(&piece.key);
                    piece.adjacent_faces = adjacent_faces.get(&piece.key).cloned().unwrap_or_default();
                    piece.classify();
                    piece
                })
                .collect();
            if pieces.len() == 1 {
                return pieces.pop();
            }
            let mut joined = describe_samples(logical.points.as_ref()?, logical.pieces.clone())?;
            joined.piece_keys = pieces.iter().map(|piece| piece.key.clone()).collect();
            joined.free = pieces.iter().all(|piece| piece.free);
            for face in pieces.iter().flat_map(|piece| &piece.adjacent_faces) {
                if !joined.adjacent_faces.iter().any(|seen| seen.face_key == face.face_key) {
                    joined.adjacent_faces.push(face.clone());
                }
            }
            let first = &pieces[0];
            if pieces.iter().all(|piece| piece.dihedral == first.dihedral) {
                joined.dihedral = first.dihedral;
                joined.angle_deg = first.angle_deg;
            }
            Some(joined)
        })
        .collect();
    if !splits {
        return Ok((shown, Vec::new()));
    }
    let counted: HashSet<&Vec<[i64; 3]>> = shown.iter().flat_map(|edge| &edge.piece_keys).collect();
    let split = kernel_edges(shape)
        .into_iter()
        .filter_map(describe_edge)
        .filter(|edge| !counted.contains(&edge.key))
        .filter_map(|mut edge| {
            edge.adjacent_faces = adjacent_faces.get(&edge.key).cloned()?;
            edge.classify();
            matches!(edge.adjacent_faces.as_slice(), [a, b] if a.face != b.face).then_some(edge)
        })
        .collect();
    Ok((shown, split))
}

/// One edge of the part as [`Shape::logical_edges`] groups them: its kernel
/// pieces, and for more than one, their samples joined end to end.
pub struct LogicalEdge {
    pub pieces: Vec<Edge>,
    pub(crate) points: Option<Vec<DVec3>>,
    /// Its two faces stay within a degree of one tangent plane, as a fillet meets what it was rolled on.
    pub tangent: bool,
}

/// The edges a person counts, for selection and for the viewer alike: no
/// seam, no split between faces of one surface, and one edge where only such
/// a line cut a curve in two — the rim of a bead a sphere's seam runs into.
/// See docs/GOTCHAS.md, "A seam cut the rim of a bead in two". Two faces are
/// one surface where they meet as closely as a `smooth()` is held to, so a
/// blend the build accepted as curvature-continuous has no edge of its own;
/// see docs/GOTCHAS.md, "A smooth blend drew half of its boundaries".
pub fn logical_edges(shape: &Shape) -> Result<Vec<LogicalEdge>> {
    let groups = shape
        .logical_edges(SMOOTH_COS.acos(), SMOOTH_TANGENT_TOLERANCE_DEG.to_radians(), SMOOTH_CURVATURE_TOLERANCE)
        .map_err(|e| anyhow::anyhow!("the kernel could not group the part's edges: {e}; please report the script"))?;
    groups
        .into_iter()
        .map(|opencascade::surfacing::EdgeGroup { pieces, tangent }| {
            if pieces.len() == 1 {
                return Ok(LogicalEdge { pieces, points: None, tangent });
            }
            let runs: Vec<Vec<DVec3>> = pieces.iter().map(|edge| edge.approximation_segments().collect()).collect();
            let points = joined_end_to_end(runs).ok_or_else(|| {
                anyhow::anyhow!(
                    "the kernel grouped {} edges into one that do not meet end to end; please report the script",
                    pieces.len()
                )
            })?;
            Ok(LogicalEdge { pieces, points: Some(points), tangent })
        })
        .collect()
}

/// Sampled runs chained into one polyline, each turned to follow the last.
pub(crate) fn joined_end_to_end(mut runs: Vec<Vec<DVec3>>) -> Option<Vec<DVec3>> {
    const MEET: f64 = 1e-4;
    let meets = |a: DVec3, b: DVec3| a.distance(b) <= MEET;
    runs.retain(|run| run.len() >= 2);
    let mut chain = runs.pop()?;
    while !runs.is_empty() {
        let (start, end) = (chain[0], *chain.last()?);
        let next = runs.iter().position(|run| {
            meets(run[0], end) || meets(*run.last().unwrap(), end) || meets(run[0], start) || meets(*run.last().unwrap(), start)
        })?;
        let mut run = runs.swap_remove(next);
        if meets(run[0], end) || meets(*run.last()?, end) {
            if !meets(run[0], end) {
                run.reverse();
            }
            chain.extend(run.into_iter().skip(1));
        } else {
            if !meets(*run.last()?, start) {
                run.reverse();
            }
            run.pop();
            run.extend(chain);
            chain = run;
        }
    }
    Some(chain)
}

/// Every kernel edge once, seams included: what a tag records and lineage
/// follows, below the edges selection counts.
pub(in crate::backend) fn kernel_edges(shape: &Shape) -> Vec<Edge> {
    let mut seen = HashSet::new();
    shape
        .edges()
        .filter(|edge| describe_edge(edge.clone()).is_some_and(|described| seen.insert(described.key)))
        .collect()
}

/// `items` with every repeat of an earlier one dropped, by sub-shape identity
/// (`IsSame`: the same `TShape` at the same location, orientation aside).
pub(in crate::backend) fn unique_by_identity<T>(items: Vec<T>, identity: impl Fn(&T) -> Identity<'_>) -> Vec<T> {
    let keep: Vec<bool> = {
        let mut seen = HashSet::new();
        items.iter().map(|item| seen.insert(identity(item))).collect()
    };
    items.into_iter().zip(keep).filter_map(|(item, keep)| keep.then_some(item)).collect()
}

pub(in crate::backend) fn unique_faces(faces: Vec<Face>) -> Vec<Face> {
    unique_by_identity(faces, Face::identity)
}

pub(in crate::backend) fn unique_edges(edges: Vec<Edge>) -> Vec<Edge> {
    unique_by_identity(edges, Edge::identity)
}

/// Group the endpoints of the current logical edges into selectable vertices.
///
/// The wrapper exposes reliable endpoint coordinates but not a vertex explorer.
/// These coordinates are exact B-rep values; the micro-millimetre key only
/// reconciles tiny representation noise between incident edge endpoints. Closed
/// curve seams do not make a geometric corner, so they are not a vertex target.
pub(in crate::backend) fn selectable_vertices(shape: &Shape) -> Result<Vec<SelectableVertex>> {
    let mut vertices = BTreeMap::<[i64; 3], SelectableVertex>::new();
    for selectable in selectable_edges(shape)? {
        let [start, end] = selectable.ends;
        if (end - start).length_squared() <= 1e-16 {
            continue;
        }
        vertices
            .entry(vertex_key(start))
            .or_insert_with(|| SelectableVertex {
                point: start,
                incident: Vec::new(),
            })
            .incident
            .extend(selectable.edges.iter().cloned());
        vertices
            .entry(vertex_key(end))
            .or_insert_with(|| SelectableVertex {
                point: end,
                incident: Vec::new(),
            })
            .incident
            .extend(selectable.edges);
    }
    Ok(vertices.into_values().collect())
}

pub(in crate::backend) fn vertex_key(point: DVec3) -> [i64; 3] {
    [
        (point.x * 1_000_000.0).round() as i64,
        (point.y * 1_000_000.0).round() as i64,
        (point.z * 1_000_000.0).round() as i64,
    ]
}

