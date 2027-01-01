use super::*;
use opencascade::inspect::{EdgeAdjacentFace, EdgeFaceMap, SurfaceType};

/// A kernel edge plus the exact geometry the selector language can reason about.
///
/// Computed from the exact B-rep via `BRepAdaptor_Curve` and
/// `TopExp::MapShapesAndAncestors`, never from viewport tessellation or
/// polyline circle fits.
pub(crate) struct SelectableEdge {
    /// The kernel edges this edge is made of, more than one where a hidden
    /// seam or split cut one curve; see [`logical_edges`].
    pub(crate) edges: Vec<Edge>,
    /// Where the edge starts and ends, one point for a closed curve.
    pub(crate) ends: [DVec3; 2],
    pub(crate) centre: DVec3,
    pub(crate) direction: Option<DVec3>,
    pub(crate) curve: EdgeCurveKind,
    pub(crate) circle: Option<CircleInfo>,
    pub(crate) adjacent_faces: Vec<AdjacentFaceInfo>,
    /// Exact arc length, in mm.
    pub(crate) length: f64,
    /// How the two faces meet here, once the adjacent faces are known.
    pub(crate) dihedral: Option<Dihedral>,
    /// The turn between the two outward normals, in degrees: 0 is flat, 90 a
    /// box edge, whichever way it turns.
    pub(crate) angle_deg: f64,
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

/// Exact circle geometry of a circular edge from `BRepAdaptor_Curve::Circle()`.
#[derive(Clone, Copy)]
pub(crate) struct CircleInfo {
    pub(crate) centre: DVec3,
    pub(crate) normal: DVec3,
    pub(crate) radius: f64,
    pub(crate) closed: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct AdjacentFaceInfo {
    pub(crate) normal: DVec3,
    /// Point on both the edge and this face where `normal` and `along` were
    /// measured (arc-length midpoint of the edge, with fallback if degenerate).
    pub(crate) at: DVec3,
    /// The edge's direction of travel in this face's wire, at `at`. With the
    /// outward normal it says which side of the edge the face lies on:
    /// `normal × along` points into the face.
    pub(crate) along: DVec3,
    /// Canonical 0-based face index in `Shape::face_map()` order.
    pub(crate) face: usize,
}

impl From<EdgeAdjacentFace> for AdjacentFaceInfo {
    fn from(adj: EdgeAdjacentFace) -> Self {
        Self {
            normal: adj.normal,
            at: adj.at,
            along: adj.along,
            face: adj.face,
        }
    }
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
    let ids: HashSet<Identity<'_>> = edges.iter().map(Edge::identity).collect();
    match selectable_edges(shape) {
        Ok(described) => {
            let matched: Vec<SelectableEdge> = described
                .into_iter()
                .filter(|edge| edge.edges.iter().any(|piece| ids.contains(&piece.identity())))
                .collect();
            format!(" The edges, shortest first:{}", list_edges(&matched, 6))
        }
        Err(e) => format!(" The edges could not be listed: {e}"),
    }
}

/// The widest turn between the two faces of any of `edges`, in degrees.
pub(in crate::backend) fn widest_turn(shape: &Shape, edges: &[Edge]) -> Option<f64> {
    let ids: HashSet<Identity<'_>> = edges.iter().map(Edge::identity).collect();
    let described = selectable_edges(shape).ok()?;
    described
        .iter()
        .filter(|edge| edge.edges.iter().any(|piece| ids.contains(&piece.identity())))
        .map(|edge| edge.angle_deg)
        .max_by(f64::total_cmp)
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

/// Describe one kernel edge from exact `BRepAdaptor_Curve` geometry.
pub(in crate::backend) fn describe_edge(edge: Edge) -> Option<SelectableEdge> {
    let info = edge.curve_info()?;
    let circle = info.circle.map(|c| CircleInfo {
        centre: c.center,
        normal: c.axis,
        radius: c.radius,
        closed: c.closed,
    });
    let curve = if info.is_straight {
        EdgeCurveKind::Line
    } else if circle.is_some() {
        EdgeCurveKind::Circle
    } else {
        EdgeCurveKind::Other
    };
    Some(SelectableEdge {
        edges: vec![edge],
        ends: [info.start, info.end],
        centre: info.centroid,
        direction: info.line_direction,
        curve,
        circle,
        adjacent_faces: Vec::new(),
        length: info.length,
        dihedral: None,
        angle_deg: 0.0,
        free: false,
    })
}

/// Direction-independent polyline key used solely by `TreatmentFeatures::edge_owners`
/// to match rendered viewport edge polylines in `serve.rs`. Never used for topology
/// or lineage inside the kernel.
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

fn polyline_midpoint(points: &[DVec3]) -> DVec3 {
    let total: f64 = points.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    if total <= 1e-12 {
        return points[points.len() / 2];
    }
    let half = 0.5 * total;
    let mut acc = 0.0;
    for w in points.windows(2) {
        let seg = (w[1] - w[0]).length();
        if acc + seg >= half && seg > 1e-12 {
            return w[0].lerp(w[1], (half - acc) / seg);
        }
        acc += seg;
    }
    *points.last().unwrap()
}

fn polyline_centroid(points: &[DVec3]) -> DVec3 {
    let mut sum = DVec3::ZERO;
    let mut total = 0.0;
    for w in points.windows(2) {
        let seg = (w[1] - w[0]).length();
        sum += 0.5 * (w[0] + w[1]) * seg;
        total += seg;
    }
    if total > 1e-12 {
        sum / total
    } else {
        points[0]
    }
}

fn join_pieces(pieces: Vec<SelectableEdge>, points: Option<&[DVec3]>) -> Option<SelectableEdge> {
    if pieces.len() == 1 {
        return pieces.into_iter().next();
    }
    let pts = points.filter(|p| p.len() >= 2)?;
    let ends = [pts[0], *pts.last()?];
    let length: f64 = pieces.iter().map(|p| p.length).sum();
    let edges: Vec<Edge> = pieces.iter().flat_map(|p| p.edges.iter().cloned()).collect();

    let same_line = pieces[0].direction.and_then(|first_dir| {
        let all_match = pieces[1..].iter().all(|p| {
            p.curve == EdgeCurveKind::Line
                && p.direction.is_some_and(|d| d.dot(first_dir).abs() >= 1.0 - 1e-6)
        });
        all_match.then(|| {
            let chord = ends[1] - ends[0];
            if chord.length_squared() > 1e-16 {
                chord.normalize()
            } else {
                first_dir
            }
        })
    });

    let same_circle = pieces[0].circle.and_then(|first| {
        let tol = (first.radius * 1e-4).max(1e-5);
        let all_match = pieces[1..].iter().all(|p| {
            p.circle.is_some_and(|c| {
                (c.radius - first.radius).abs() <= tol
                    && c.centre.distance(first.centre) <= tol
                    && c.normal.dot(first.normal).abs() >= 1.0 - 1e-5
            })
        });
        all_match.then(|| {
            let closed = (first.radius > 1e-8 && length / first.radius >= std::f64::consts::TAU - 1e-4)
                || ends[0].distance(ends[1]) <= tol;
            CircleInfo {
                centre: first.centre,
                normal: first.normal,
                radius: first.radius,
                closed,
            }
        })
    });

    let (curve, direction, circle, centre) = if let Some(dir) = same_line {
        (EdgeCurveKind::Line, Some(dir), None, 0.5 * (ends[0] + ends[1]))
    } else if let Some(c) = same_circle {
        let centre = if c.closed {
            c.centre
        } else {
            let p = polyline_midpoint(pts);
            let radial = p - c.centre;
            let in_plane = radial - c.normal * radial.dot(c.normal);
            if in_plane.length_squared() > 1e-16 {
                c.centre + in_plane.normalize() * c.radius
            } else {
                p
            }
        };
        (EdgeCurveKind::Circle, None, Some(c), centre)
    } else {
        let closed = ends[0].distance_squared(ends[1]) <= 1e-10;
        let centre = if closed { polyline_centroid(pts) } else { polyline_midpoint(pts) };
        (EdgeCurveKind::Other, None, None, centre)
    };

    let mut adjacent_faces: Vec<AdjacentFaceInfo> = Vec::new();
    for face in pieces.iter().flat_map(|p| &p.adjacent_faces) {
        if !adjacent_faces.iter().any(|seen| seen.face == face.face) {
            adjacent_faces.push(*face);
        }
    }
    let free = pieces.iter().all(|p| p.free);
    let first = &pieces[0];
    let (dihedral, angle_deg) = if pieces.iter().all(|p| p.dihedral == first.dihedral) {
        (first.dihedral, first.angle_deg)
    } else {
        (None, 0.0)
    };

    Some(SelectableEdge {
        edges,
        ends,
        centre,
        direction,
        curve,
        circle,
        adjacent_faces,
        length,
        dihedral,
        angle_deg,
        free,
    })
}

/// Resolve an authored selector against the *current* exact shape.
pub(crate) fn selectable_edges(shape: &Shape) -> Result<Vec<SelectableEdge>> {
    Ok(edges_shown_and_split(shape, false)?.0)
}

/// [`selectable_edges`], and with `splits` the kernel edges it leaves out
/// between two faces: a curvature-continuous blend meets a flat with no
/// change of bend, so no one counts an edge there, and whoever reads which
/// faces a blend joins still has to cross it.
pub(crate) fn edges_shown_and_split(
    shape: &Shape,
    splits: bool,
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_shown_and_split_of(shape, splits, &logical_edges(shape)?)
}

/// [`edges_shown_and_split`] with the shape's [`logical_edges`] already in hand.
pub(crate) fn edges_shown_and_split_of(
    shape: &Shape,
    splits: bool,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_with_faces(&shape.edge_face_map(), splits, logical)
}

/// Build [`SelectableEdge`]s from the exact topological [`EdgeFaceMap`] and
/// [`logical_edges`].
pub(in crate::backend) fn edges_with_faces(
    map: &EdgeFaceMap,
    splits: bool,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    let shown: Vec<SelectableEdge> = logical
        .iter()
        .filter_map(|logical| {
            let pieces: Vec<SelectableEdge> = logical
                .pieces
                .iter()
                .filter_map(|edge| {
                    let mut piece = describe_edge(edge.clone())?;
                    piece.free = map.is_free(edge);
                    piece.adjacent_faces = map
                        .adjacent_faces(edge)
                        .into_iter()
                        .map(AdjacentFaceInfo::from)
                        .collect();
                    piece.classify();
                    Some(piece)
                })
                .collect();
            if pieces.is_empty() {
                return None;
            }
            join_pieces(pieces, logical.points.as_deref())
        })
        .collect();
    if !splits {
        return Ok((shown, Vec::new()));
    }
    let counted: HashSet<Identity<'_>> = shown
        .iter()
        .flat_map(|edge| edge.edges.iter().map(Edge::identity))
        .collect();
    let split = (0..map.edge_count())
        .filter_map(|idx| {
            let edge = map.edge(idx);
            if counted.contains(&edge.identity()) {
                return None;
            }
            let mut described = describe_edge(edge)?;
            described.adjacent_faces = map
                .adjacent_faces_at(idx)
                .into_iter()
                .map(AdjacentFaceInfo::from)
                .collect();
            described.classify();
            matches!(described.adjacent_faces.as_slice(), [a, b] if a.face != b.face)
                .then_some(described)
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

/// Every kernel edge once by OCCT `IsSame` identity, seams included: what a tag
/// records and lineage follows, below the edges selection counts.
pub(in crate::backend) fn kernel_edges(shape: &Shape) -> Vec<Edge> {
    unique_edges(shape.edges().collect())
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

/// A kernel face plus the exact surface geometry the selector language reasons about.
///
/// Computed from the exact B-rep via `BRepAdaptor_Surface` and `BRepGProp`,
/// indexed in `Shape::edge_face_map()` / `Shape::face_map()` order.
pub(crate) struct SelectableFace {
    pub(crate) index: usize,
    pub(crate) face: Face,
    pub(crate) centre: DVec3,
    pub(crate) surface_kind: Option<SurfaceKind>,
    /// Outward unit normal for planar faces (`SurfaceType::Plane`, or flat B-spline).
    pub(crate) normal: Option<DVec3>,
    /// Symmetry axis unit direction for `Cylinder`, `Cone`, and `Torus`.
    pub(crate) axis: Option<DVec3>,
}

/// Build [`SelectableFace`]s in canonical `map` face index order from exact
/// `BRepAdaptor_Surface` bindings.
pub(in crate::backend) fn selectable_faces_of(map: &EdgeFaceMap) -> Vec<SelectableFace> {
    (0..map.face_count())
        .map(|index| {
            let face = map.face(index);
            let centre = face.center_of_mass();
            let info = face.surface_info();
            let surface_kind = info.and_then(|s| match s.kind {
                SurfaceType::Plane => Some(SurfaceKind::Plane),
                SurfaceType::Cylinder => Some(SurfaceKind::Cylinder),
                SurfaceType::Cone => Some(SurfaceKind::Cone),
                SurfaceType::Sphere => Some(SurfaceKind::Sphere),
                SurfaceType::Torus => Some(SurfaceKind::Torus),
                SurfaceType::BSpline => Some(SurfaceKind::Bspline),
                SurfaceType::Other => None,
            });
            let normal = info.and_then(|s| s.normal).or_else(|| {
                // Non-uniform scaling turns planes into flat B-splines; detect
                // flat non-analytic faces by checking sample normal agreement.
                if matches!(surface_kind, Some(SurfaceKind::Bspline) | None) {
                    let pts = Shape::from(face.clone()).face_grid(2);
                    let normals: Vec<DVec3> = pts
                        .into_iter()
                        .filter_map(|p| face.normal_at(p).try_normalize())
                        .collect();
                    let first = *normals.first()?;
                    normals
                        .iter()
                        .all(|n| n.dot(first) >= PARALLEL_TOLERANCE)
                        .then_some(first)
                } else {
                    None
                }
            });
            let axis = info.and_then(|s| s.axis);
            SelectableFace {
                index,
                face,
                centre,
                surface_kind,
                normal,
                axis,
            }
        })
        .collect()
}

/// Human-readable listing of faces for selection refusals and expectation failures.
pub(in crate::backend) fn list_faces(faces: &[SelectableFace], limit: usize) -> String {
    let mut out = String::new();
    for face in faces.iter().take(limit) {
        let kind = match face.surface_kind {
            Some(SurfaceKind::Plane) => "plane",
            Some(SurfaceKind::Cylinder) => "cylinder",
            Some(SurfaceKind::Cone) => "cone",
            Some(SurfaceKind::Sphere) => "sphere",
            Some(SurfaceKind::Torus) => "torus",
            Some(SurfaceKind::Bspline) => "bspline",
            None => "surface",
        };
        let orient = if let Some(n) = face.normal {
            format!(" facing ({:.2}, {:.2}, {:.2})", n.x, n.y, n.z)
        } else if let Some(a) = face.axis {
            format!(" axis ({:.2}, {:.2}, {:.2})", a.x, a.y, a.z)
        } else {
            String::new()
        };
        out.push_str(&format!(
            "\n  {kind} at ({:.2}, {:.2}, {:.2}){orient}",
            face.centre.x, face.centre.y, face.centre.z
        ));
    }
    if faces.len() > limit {
        out.push_str(&format!("\n  … and {} more", faces.len() - limit));
    }
    out
}

/// Group the endpoints of the given logical edges into selectable vertices.
///
/// Closed curve seams do not make a geometric corner, so they are not a vertex target.
pub(in crate::backend) fn selectable_vertices_of(edges: &[SelectableEdge]) -> Vec<SelectableVertex> {
    let mut vertices = BTreeMap::<[i64; 3], SelectableVertex>::new();
    for selectable in edges {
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
            .extend(selectable.edges.iter().cloned());
    }
    vertices.into_values().collect()
}

#[cfg(test)]
pub(in crate::backend) fn selectable_vertices(shape: &Shape) -> Result<Vec<SelectableVertex>> {
    Ok(selectable_vertices_of(&selectable_edges(shape)?))
}

pub(in crate::backend) fn vertex_key(point: DVec3) -> [i64; 3] {
    [
        (point.x * 1_000_000.0).round() as i64,
        (point.y * 1_000_000.0).round() as i64,
        (point.z * 1_000_000.0).round() as i64,
    ]
}
