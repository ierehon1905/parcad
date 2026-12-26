//! Kernel-resolved [`FrameRef`] evaluation, [`Op::Place`], and [`Op::DefineAnchor`].

use super::*;
use parcad_core::frame_ref::{
    FrameAim, FrameAxis, FrameLine, FrameReach, FrameRef, OverTarget, PlacementAnchor, SideAlign,
};
use parcad_core::selectors::SelectorFrameRef;

/// How far `reach` may slide a frame, matching `REACH_MAX_MM` in `app/src/dsl/frames.ts`.
const REACH_MAX_MM: f64 = 10_000.0;

/// An exact orthonormal right-handed frame resolved in OCCT, optionally
/// retaining the B-rep face it was read from (for `.edge(side)`).
#[derive(Clone)]
pub(in crate::backend) struct ResolvedFrame {
    pub(in crate::backend) origin: DVec3,
    pub(in crate::backend) x: DVec3,
    pub(in crate::backend) y: DVec3,
    pub(in crate::backend) z: DVec3,
    pub(in crate::backend) face: Option<Face>,
}

impl ResolvedFrame {
    pub(in crate::backend) fn to_kernel_anchor(&self) -> KernelAnchor {
        KernelAnchor {
            origin: self.origin,
            x: self.x,
            y: self.y,
            z: self.z,
        }
    }
}

/// Canonical tangent X axis for a face normal `z`: level and to the right seen
/// from outside (`normalize([0,0,1] × z)`), falling back to `[1,0,0]` when
/// vertical — matching `faceFrame()` in `app/src/dsl/frames.ts`.
pub(in crate::backend) fn canonical_x_for_z(z: DVec3) -> DVec3 {
    let across = DVec3::Z.cross(z);
    if across.length() < 1e-9 {
        DVec3::X
    } else {
        across.normalize()
    }
}

pub(in crate::backend) fn canonical_face_frame(
    origin: DVec3,
    z: DVec3,
    face: Option<Face>,
) -> ResolvedFrame {
    let z = z.normalize();
    let x = canonical_x_for_z(z);
    let y = z.cross(x).normalize();
    ResolvedFrame { origin, x, y, z, face }
}

fn frame_axis_dir(axis: FrameAxis, x: DVec3, y: DVec3) -> DVec3 {
    match axis {
        FrameAxis::PosX => x,
        FrameAxis::NegX => -x,
        FrameAxis::PosY => y,
        FrameAxis::NegY => -y,
    }
}

/// Compute a face's exact origin and outward unit normal.
/// Planar faces use their exact area centroid and analytic normal; curved faces
/// evaluate an interior UV sample point and exact orientation-aware `normal_at`.
fn face_origin_and_normal(face: &SelectableFace, id: NodeId, label: &str) -> Result<(DVec3, DVec3)> {
    if let Some(normal) = face.normal.and_then(|n| n.try_normalize()) {
        return Ok((face.centre, normal));
    }
    let shape = Shape::from(face.face.clone());
    for per_side in [1usize, 3] {
        let mut pts = shape.face_grid(per_side);
        pts.sort_by(|a, b| a.distance_squared(face.centre).total_cmp(&b.distance_squared(face.centre)));
        for pt in pts {
            if let Some(n) = face.face.normal_at(pt).try_normalize() {
                return Ok((pt, n));
            }
        }
    }
    if let Some(n) = face.face.normal_at_center().try_normalize() {
        return Ok((face.centre, n));
    }
    bail!(
        "node {id} ({label}) matched a face at ({:.2}, {:.2}, {:.2}) whose outward normal could not be evaluated",
        face.centre.x,
        face.centre.y,
        face.centre.z
    )
}

/// Exact reach of a planar face's boundary along unit direction `dir` when every
/// edge is a straight line or circular arc/circle. Returns `None` if any edge
/// is a higher-order curve so the caller falls back to `bounds_optimal()`.
fn planar_edge_reach(face: &Face, dir: DVec3) -> Option<f64> {
    let shape = Shape::from(face.clone());
    let mut best = f64::NEG_INFINITY;
    let mut any = false;
    for edge in shape.edges() {
        let info = edge.curve_info()?;
        if info.length <= 1e-12 {
            continue;
        }
        any = true;
        if info.is_straight {
            best = best.max(info.start.dot(dir)).max(info.end.dot(dir));
        } else if let Some(c) = info.circle {
            if c.closed {
                let in_plane = dir - c.axis * dir.dot(c.axis);
                best = best.max(c.center.dot(dir) + c.radius * in_plane.length());
            } else {
                let r = c.radius;
                if r <= 1e-12 {
                    return None;
                }
                let u = (info.start - c.center) / r;
                let v = info.start_tangent;
                if (u.length() - 1.0).abs() > 1e-4
                    || (v.length() - 1.0).abs() > 1e-4
                    || u.dot(v).abs() > 1e-4
                {
                    return None;
                }
                let sweep = info.length / r;
                let a = r * u.dot(dir);
                let b = r * v.dot(dir);
                let base = c.center.dot(dir);
                best = best.max(info.start.dot(dir)).max(info.end.dot(dir));
                let peak = b.atan2(a).rem_euclid(std::f64::consts::TAU);
                if peak <= sweep + 1e-9 {
                    best = best.max(base + a.hypot(b));
                }
            }
        } else {
            return None;
        }
    }
    (any && best.is_finite()).then_some(best)
}

fn face_reach_along(
    face: &Face,
    fx: DVec3,
    fy: DVec3,
    fz: DVec3,
    side: FrameAxis,
    dir: DVec3,
    id: NodeId,
    label: &str,
) -> Result<f64> {
    if face
        .surface_info()
        .is_some_and(|s| s.kind == opencascade::inspect::SurfaceType::Plane)
    {
        if let Some(best) = planar_edge_reach(face, dir) {
            return Ok(best);
        }
    }
    let inv_rot = DMat3::from_cols(fx, fy, fz).transpose();
    let aligned = apply_rigid(Shape::from(face.clone()), inv_rot, DVec3::ZERO);
    let Some((lo, hi)) = aligned.bounds_optimal() else {
        bail!("node {id} ({label}) edge() could not measure the face's bounds");
    };
    Ok(match side {
        FrameAxis::PosX => hi.x,
        FrameAxis::NegX => -lo.x,
        FrameAxis::PosY => hi.y,
        FrameAxis::NegY => -lo.y,
    })
}

/// Resolve any [`DirectionRef`] (cardinal axis, vector, or literal/symbolic frame axis).
pub(in crate::backend) fn resolve_direction_ref(
    doc: &Doc,
    dir: &DirectionRef,
    id: NodeId,
    label: &str,
) -> Result<DVec3> {
    match dir {
        DirectionRef::Cardinal(a) => Ok(axis_direction_vector(*a)),
        DirectionRef::Vector(v) => DVec3::from_array(*v)
            .try_normalize()
            .ok_or_else(|| anyhow::anyhow!("node {id} ({label}) direction vector has zero length")),
        DirectionRef::FrameAxis { frame, axis } => match frame.as_ref() {
            SelectorFrameRef::Literal(sf) => Ok(DVec3::from_array(sf.world_axis(*axis))),
            SelectorFrameRef::Ref(fref) => {
                let resolved = resolve_frame(doc, fref, id, label)?;
                Ok(match axis {
                    AxisDirection::PosX => resolved.x,
                    AxisDirection::NegX => -resolved.x,
                    AxisDirection::PosY => resolved.y,
                    AxisDirection::NegY => -resolved.y,
                    AxisDirection::PosZ => resolved.z,
                    AxisDirection::NegZ => -resolved.z,
                })
            }
        },
    }
}

/// Evaluate a [`FrameRef`] in `doc` at world coordinates (`offset = ZERO`).
pub(in crate::backend) fn resolve_frame(
    doc: &Doc,
    frame_ref: &FrameRef,
    id: NodeId,
    label: &str,
) -> Result<ResolvedFrame> {
    match frame_ref {
        FrameRef::World { origin, x, y, z } => {
            frame_ref
                .validate()
                .map_err(|e| anyhow::anyhow!("node {id} ({label}) frame: {e}"))?;
            Ok(ResolvedFrame {
                origin: DVec3::from_array(*origin),
                x: DVec3::from_array(*x).normalize(),
                y: DVec3::from_array(*y).normalize(),
                z: DVec3::from_array(*z).normalize(),
                face: None,
            })
        }
        FrameRef::OfFace { shape, selector, expect } => {
            let built = build_node(doc, *shape, DVec3::ZERO)?;
            let selected = select_faces(doc, &built.shape, selector, &built.lineage, id, label)?;
            if let Some(exp) = expect {
                if let Some(failure) = exp.failure(selected.len(), "face") {
                    bail!(
                        "node {id} ({label}) face frame selector {selector} {failure}. \
                         The model's topology changed; inspect the current faces and pick one with \
                         shape.faces({{ on: \"tag\", facing: ..., at: ... }}).expect({{ count: 1 }}).frame(). \
                         The faces matched:{}",
                        list_faces(&selected, 12),
                    );
                }
            }
            if selected.len() != 1 {
                if selected.is_empty() {
                    bail!(
                        "node {id} ({label}) face frame selector {selector} matched 0 faces, and a frame requires exactly 1 face. \
                         Inspect the shape's faces and pick one with shape.faces({{ on: \"tag\", facing: ..., at: ... }}).expect({{ count: 1 }}).frame()."
                    );
                }
                bail!(
                    "node {id} ({label}) face frame selector {selector} matched {} faces, and a frame requires exactly 1 face. \
                     Instead of .face(...), narrow to one face with shape.faces({{ on: \"tag\", facing: ..., at: ... }}).expect({{ count: 1 }}).frame(). \
                     The faces matched:{}",
                    selected.len(),
                    list_faces(&selected, 12),
                );
            }
            let matched = &selected[0];
            let (origin, normal) = face_origin_and_normal(matched, id, label)?;
            Ok(canonical_face_frame(origin, normal, Some(matched.face.clone())))
        }
        FrameRef::Anchor { shape, name } => {
            let built = build_node(doc, *shape, DVec3::ZERO)?;
            built.anchors.resolve(name, id, label)
        }
        FrameRef::ShapeFrame { shape } => {
            let built = build_node(doc, *shape, DVec3::ZERO)?;
            Ok(built.frame.to_shape_frame())
        }
        FrameRef::Transform {
            base,
            at,
            edge,
            tilt,
            turn,
            flip,
            over,
            facing,
            aim,
            reach,
        } => {
            let mut f = resolve_frame(doc, base, id, label)?;
            if let Some(target) = over {
                let pt = match target {
                    OverTarget::Point(p) => DVec3::from_array(*p),
                    OverTarget::Frame(other) => resolve_frame(doc, other, id, label)?.origin,
                };
                let above = (pt - f.origin).dot(f.z);
                f.origin = pt - f.z * above;
            }
            if let Some([ax, ay, az]) = at {
                f.origin += f.x * *ax + f.y * *ay + f.z * *az;
            }
            if let Some(side) = edge {
                let Some(ref face) = f.face else {
                    bail!(
                        "node {id} ({label}) edge() slides along the face a frame came from, and this frame has none to slide on: \
                         it was tilted, turned with facing(), read from an anchor, or built from frame() / shape.frame(). \
                         Take .edge() before tilting"
                    );
                };
                let dir = frame_axis_dir(*side, f.x, f.y);
                let max_proj = face_reach_along(face, f.x, f.y, f.z, *side, dir, id, label)?;
                f.origin += dir * (max_proj - f.origin.dot(dir));
            }
            if let Some(FrameReach { axis, coordinate, value }) = reach {
                let line = match axis {
                    FrameLine::X => f.x,
                    FrameLine::Y => f.y,
                    FrameLine::Z => f.z,
                };
                let k = coordinate.index();
                let comp = line[k];
                let lines = [(FrameLine::X, f.x), (FrameLine::Y, f.y), (FrameLine::Z, f.z)];
                let best = lines
                    .into_iter()
                    .max_by(|a, b| a.1[k].abs().total_cmp(&b.1[k].abs()))
                    .unwrap()
                    .0;
                if comp.abs() < 1e-9 {
                    bail!(
                        "node {id} ({label}) reach(): the frame's {} never changes world {}; \
                         it lies square to it, so no slide along it reaches {} = {value}. Its {} does",
                        axis.name(),
                        coordinate.name(),
                        coordinate.name(),
                        best.name()
                    );
                }
                let distance = (*value - f.origin[k]) / comp;
                if distance.abs() > REACH_MAX_MM {
                    bail!(
                        "node {id} ({label}) reach(): reaching {} = {value} would slide the frame {:.3} mm along its {}, \
                         past the {} m reach stops at",
                        coordinate.name(),
                        distance.abs(),
                        axis.name(),
                        REACH_MAX_MM / 1000.0
                    );
                }
                f.origin += line * distance;
            }
            if let Some(dir) = facing {
                let z = resolve_direction_ref(doc, dir, id, label)?;
                f = canonical_face_frame(f.origin, z, None);
            }
            if let Some(FrameAim { target, away, up }) = aim {
                let method = if *away { "awayFrom" } else { "toward" };
                let pt = match target {
                    OverTarget::Point(p) => DVec3::from_array(*p),
                    OverTarget::Frame(other) => resolve_frame(doc, other, id, label)?.origin,
                };
                let delta = if *away { f.origin - pt } else { pt - f.origin };
                if delta.length() <= 1e-9 {
                    bail!(
                        "node {id} ({label}) {method}(): target coincides with this frame's origin \
                         ({:.3}, {:.3}, {:.3}); aim at a distinct point or frame",
                        f.origin.x, f.origin.y, f.origin.z
                    );
                }
                let z = delta.normalize();
                if let Some(up_ref) = up {
                    let u = resolve_direction_ref(doc, up_ref, id, label)?;
                    let across = u.cross(z);
                    if across.length() < 1e-9 {
                        bail!(
                            "node {id} ({label}) {method}(): `up` direction ({:.3}, {:.3}, {:.3}) is parallel \
                             to the aim axis ({:.3}, {:.3}, {:.3}); pass an `up` direction not collinear with the aim axis",
                            u.x, u.y, u.z, z.x, z.y, z.z
                        );
                    }
                    let x = across.normalize();
                    let y = z.cross(x).normalize();
                    f = ResolvedFrame { origin: f.origin, x, y, z, face: None };
                } else {
                    f = canonical_face_frame(f.origin, z, None);
                }
            }
            if let Some(t) = tilt {
                let dir = frame_axis_dir(t.toward, f.x, f.y);
                let (s, c) = t.degrees.to_radians().sin_cos();
                let z = (f.z * c + dir * s).normalize();
                let leaned = (dir * c - f.z * s).normalize();
                match t.toward {
                    FrameAxis::PosX => f.x = leaned,
                    FrameAxis::NegX => f.x = -leaned,
                    FrameAxis::PosY => f.y = leaned,
                    FrameAxis::NegY => f.y = -leaned,
                }
                f.z = z;
                f.face = None;
            }
            if let Some(deg) = turn {
                let (s, c) = deg.to_radians().sin_cos();
                let nx = (f.x * c + f.y * s).normalize();
                let ny = (f.y * c - f.x * s).normalize();
                f.x = nx;
                f.y = ny;
            }
            if *flip {
                f.y = -f.y;
                f.z = -f.z;
            }
            Ok(f)
        }
    }
}

/// Extract a unit rotation axis and angle (radians) for any proper right-handed
/// rotation matrix `rot`, returning `None` when `rot` is the identity.
pub(in crate::backend) fn rigid_axis_angle(rot: DMat3) -> Option<(DVec3, f64)> {
    let q = glam::DQuat::from_mat3(&rot).normalize();
    let (axis, angle) = q.to_axis_angle();
    if angle.abs() <= 1e-12 || axis.length_squared() < 1e-12 {
        None
    } else {
        Some((axis.normalize(), angle))
    }
}

/// Apply the exact rigid transform `p -> rot * p + shift` to an OCCT shape.
pub(in crate::backend) fn apply_rigid(shape: Shape, rot: DMat3, shift: DVec3) -> Shape {
    let turned = match rigid_axis_angle(rot) {
        Some((axis, angle)) => shape.rotated(DVec3::ZERO, axis, angle),
        None => shape,
    };
    if shift.length_squared() <= 1e-24 {
        turned
    } else {
        turned.translated(shift)
    }
}

/// Compute the rigid transform `(R, d)` (`p -> R * p + d`) placing `child`
/// (a single solid or multi-body group) into `target` according to `anchor`.
pub(in crate::backend) fn compute_place_rigid(
    doc: &Doc,
    child: &BuiltShape,
    target: &FrameRef,
    anchor: &PlacementAnchor,
    id: NodeId,
    label: &str,
) -> Result<(DMat3, DVec3)> {
    let dst = resolve_frame(doc, target, id, label)?;
    match anchor {
        PlacementAnchor::Origin => {
            let rot = DMat3::from_cols(dst.x, dst.y, dst.z);
            Ok((rot, dst.origin))
        }
        PlacementAnchor::BoxSides { x, y, z } => {
            let Some((lo, hi)) = combined_bounds_optimal(child) else {
                bail!("node {id} ({label}) place() could not measure the shape's bounding box");
            };
            let pick = |align: SideAlign, min: f64, max: f64| match align {
                SideAlign::Origin => 0.0,
                SideAlign::Min => min,
                SideAlign::Max => max,
                SideAlign::Center => 0.5 * (min + max),
            };
            let a = DVec3::new(pick(*x, lo.x, hi.x), pick(*y, lo.y, hi.y), pick(*z, lo.z, hi.z));
            let rot = DMat3::from_cols(dst.x, dst.y, dst.z);
            Ok((rot, dst.origin - rot * a))
        }
        PlacementAnchor::MateFrame { frame, gap, turn, flush } => {
            let src = resolve_frame(doc, frame, id, label)?;
            let (s, c) = turn.to_radians().sin_cos();
            let tx = (dst.x * c + dst.y * s).normalize();
            let ty = (dst.y * c - dst.x * s).normalize();
            let dst_origin = dst.origin + dst.z * *gap;
            // Default (`flush == false`) opposes z (`src -> (tx, -ty, -dst.z)`);
            // `flush == true` aligns coplanar (`src -> (tx, ty, dst.z)`).
            let dst_basis = if *flush {
                DMat3::from_cols(tx, ty, dst.z)
            } else {
                DMat3::from_cols(tx, -ty, -dst.z)
            };
            let rot = dst_basis * DMat3::from_cols(src.x, src.y, src.z).transpose();
            Ok((rot, dst_origin - rot * src.origin))
        }
    }
}

/// Compute the rigid `(R, d)` of an `Op::Place` node without rebuilding its
/// final shape (used by `target_transforms` for edge-target preview).
pub(in crate::backend) fn place_rigid_for_node(
    doc: &Doc,
    id: NodeId,
    child: NodeId,
    target: &FrameRef,
    anchor: &PlacementAnchor,
) -> Result<(DMat3, DVec3)> {
    let label = doc.node(id).ok().and_then(|n| n.tag.as_deref()).unwrap_or("untagged");
    let inner = build_node(doc, child, DVec3::ZERO)?;
    compute_place_rigid(doc, &inner, target, anchor, id, label)
}

/// Lower `Op::Place`: build `child` at the origin, resolve `target` / `anchor`,
/// apply the exact rigid transform plus accumulated `offset`, and carry
/// lineage, features, collisions, frame, and anchors through.
#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_place(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: NodeId,
    target: &FrameRef,
    anchor: &PlacementAnchor,
) -> Result<BuiltShape> {
    let inner = build_node(doc, child, DVec3::ZERO)?;
    breadcrumb(&format!("place node {id} ({label})"));
    let (rot, shift) = compute_place_rigid(doc, &inner, target, anchor, id, label)?;
    let total_shift = shift + offset;
    if let Some(members) = inner.group {
        let (shape, moved) = transform_group_rigid(members, rot, total_shift);
        return Ok(BuiltShape {
            shape,
            lineage: EdgeLineage::default(),
            features: TreatmentFeatures::default(),
            collisions: Vec::new(),
            frame: inner.frame.transformed_rigid(rot, total_shift),
            anchors: inner.anchors.transformed_rigid(rot, total_shift),
            group: Some(moved),
        }
        .named(node.tag.as_deref()));
    }
    Ok(transform_single_rigid(inner, rot, total_shift).named(node.tag.as_deref()))
}

/// Lower `Op::DefineAnchor`: build `child` at `offset`, resolve `frame` at the
/// origin, shift its origin by `offset`, and attach it under `name`.
#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_define_anchor(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: NodeId,
    name: &str,
    frame: &FrameRef,
) -> Result<BuiltShape> {
    let mut built = build_node(doc, child, offset)?;
    breadcrumb(&format!("define anchor {name:?} at node {id} ({label})"));
    let resolved = resolve_frame(doc, frame, id, label)?;
    let anchor = resolved.to_kernel_anchor().translated(offset);
    built.anchors = built.anchors.define(name.to_owned(), anchor);
    Ok(built.named(node.tag.as_deref()))
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn rigid_axis_angle_recovers_identity_ninety_half_turn_and_mate() {
        assert!(rigid_axis_angle(DMat3::IDENTITY).is_none());
        let cases = [
            DMat3::from_rotation_z(std::f64::consts::FRAC_PI_2),
            DMat3::from_rotation_x(std::f64::consts::PI),
            DMat3::from_rotation_y(std::f64::consts::PI),
            DMat3::from_rotation_z(std::f64::consts::PI),
            DMat3::from_axis_angle(DVec3::new(1.0, 2.0, -3.0).normalize(), std::f64::consts::PI),
            DMat3::from_axis_angle(DVec3::new(-2.0, 1.0, 0.5).normalize(), 0.73),
        ];
        for rot in cases {
            let (axis, angle) = rigid_axis_angle(rot).expect("non-identity rotation");
            let rebuilt = DMat3::from_axis_angle(axis, angle);
            for col in [DVec3::X, DVec3::Y, DVec3::Z] {
                assert!((rebuilt * col - rot * col).length() < 1e-12, "rot={rot:?} rebuilt={rebuilt:?}");
            }
        }
    }
}
