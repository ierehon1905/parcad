//! Kernel evaluation for composable multi-body groups (`Op::Group`,
//! `Op::GroupMember`, and group-aware rigid/scale transforms).

use crate::backend::*;

/// Lower `Op::Group`: build each member unfused at `offset`, keep them
/// separately under `BuiltShape::group`, build a compound `shape` covering all
/// members, and merge member anchors onto the group.
pub(in crate::backend) fn lower_group(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    bodies: &[parcad_core::graph::NamedBody],
) -> Result<BuiltShape> {
    if bodies.is_empty() {
        bail!("node {id} ({label}) is an empty group");
    }
    breadcrumb(&format!("group node {id} ({label}) with {} bodies", bodies.len()));
    let mut members: Vec<(String, BuiltShape)> = Vec::with_capacity(bodies.len());
    let mut anchor_sets: Vec<KernelAnchors> = Vec::with_capacity(bodies.len());
    for body in bodies {
        let built = build_node(doc, body.child, offset)?;
        if built.group.is_some() {
            bail!(
                "node {id} ({label}) nests a group directly under {:?}; extract its bodies first",
                body.name
            );
        }
        anchor_sets.push(built.anchors.clone());
        members.push((body.name.clone(), built));
    }
    let shape = compound_of(members.iter().map(|(_, m)| &m.shape));
    let anchors = KernelAnchors::merged(anchor_sets);
    Ok(BuiltShape {
        shape,
        lineage: EdgeLineage::default(),
        features: TreatmentFeatures::default(),
        collisions: Vec::new(),
        frame: KernelAnchor::at(offset),
        anchors,
        group: Some(members),
    }
    .named(node.tag.as_deref()))
}

/// Lower `Op::GroupMember`: evaluate `group` at `offset` and extract the named
/// member solid with its full transformed geometry, lineage, features,
/// collisions, frame, and anchors intact.
pub(in crate::backend) fn lower_group_member(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    group_id: NodeId,
    name: &str,
) -> Result<BuiltShape> {
    breadcrumb(&format!("group_member node {id} ({label}) picking {name:?} from node {group_id}"));
    let built = build_node(doc, group_id, offset)?;
    let Some(members) = built.group else {
        bail!("node {id} ({label}) asks for body {name:?} of node {group_id}, which is not a group");
    };
    let available: Vec<String> = members.iter().map(|(n, _)| n.clone()).collect();
    let Some((_, member)) = members.into_iter().find(|(n, _)| n == name) else {
        bail!(
            "node {id} ({label}) asks for body {name:?}, which is not in group node {group_id}; \
             its bodies are {}",
            available.join(", ")
        );
    };
    Ok(member.named(node.tag.as_deref()))
}

/// Exact tight bounding box across a single shape or every member of a group
/// (used by `Op::Place` with `PlacementAnchor::BoxSides`).
pub(in crate::backend) fn combined_bounds_optimal(built: &BuiltShape) -> Option<(DVec3, DVec3)> {
    let Some(members) = &built.group else {
        return built.shape.bounds_optimal();
    };
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    let mut any = false;
    for (_, member) in members {
        if let Some((a, b)) = member.shape.bounds_optimal() {
            lo = lo.min(a);
            hi = hi.max(b);
            any = true;
        }
    }
    any.then_some((lo, hi))
}

/// Apply rigid transform `p -> rot * p + shift` to one single-solid `BuiltShape`.
pub(in crate::backend) fn transform_single_rigid(
    inner: BuiltShape,
    rot: DMat3,
    shift: DVec3,
) -> BuiltShape {
    let input_shape = inner.shape.clone();
    let shape = apply_rigid(inner.shape, rot, shift);
    let features = match rigid_axis_angle(rot) {
        Some((axis, angle)) => inner.features.rotated(DVec3::ZERO, axis, angle),
        None => inner.features,
    };
    let features = if shift.length_squared() <= 1e-24 {
        features
    } else {
        features.translated(shift)
    };
    let lineage = inner
        .lineage
        .through_transform(&input_shape, &shape, |part| apply_rigid(part, rot, shift));
    let collisions = moved_collisions(inner.collisions, &|p| rot * p + shift);
    let frame = inner.frame.transformed_rigid(rot, shift);
    let anchors = inner.anchors.transformed_rigid(rot, shift);
    BuiltShape {
        shape,
        lineage,
        features,
        collisions,
        frame,
        anchors,
        group: None,
    }
}

/// Apply rigid transform `p -> rot * p + shift` to every member of a group,
/// returning the rebuilt compound shape and transformed member list.
pub(in crate::backend) fn transform_group_rigid(
    members: Vec<(String, BuiltShape)>,
    rot: DMat3,
    shift: DVec3,
) -> (Shape, Vec<(String, BuiltShape)>) {
    let moved: Vec<(String, BuiltShape)> = members
        .into_iter()
        .map(|(name, member)| (name, transform_single_rigid(member, rot, shift)))
        .collect();
    let compound = compound_of(moved.iter().map(|(_, m)| &m.shape));
    (compound, moved)
}

/// Reflect every member of a group in the plane with unit normal `n`, plus `offset`.
pub(in crate::backend) fn mirror_group(
    members: Vec<(String, BuiltShape)>,
    n: DVec3,
    offset: DVec3,
) -> (Shape, Vec<(String, BuiltShape)>) {
    let reflect_place = |shape: Shape| {
        let reflected = shape
            .scaled_uniform(DVec3::ZERO, -1.0)
            .rotated(DVec3::ZERO, n, std::f64::consts::PI);
        if offset == DVec3::ZERO {
            reflected
        } else {
            reflected.translated(offset)
        }
    };
    let moved: Vec<(String, BuiltShape)> = members
        .into_iter()
        .map(|(name, inner)| {
            let input_shape = inner.shape.clone();
            let shape = reflect_place(inner.shape);
            let features = TreatmentFeatures {
                generated: inner
                    .features
                    .generated
                    .into_iter()
                    .map(|(chain, part)| (chain, reflect_place(part)))
                    .collect(),
                resolved: inner.features.resolved,
            };
            let lineage = inner
                .lineage
                .through_transform(&input_shape, &shape, &reflect_place);
            let collisions = moved_collisions(inner.collisions, &|p| p - 2.0 * n.dot(p) * n + offset);
            let frame = inner.frame.mirrored(n, offset);
            let anchors = inner.anchors.mirrored(n, offset);
            (
                name,
                BuiltShape {
                    shape,
                    lineage,
                    features,
                    collisions,
                    frame,
                    anchors,
                    group: None,
                },
            )
        })
        .collect();
    let compound = compound_of(moved.iter().map(|(_, m)| &m.shape));
    (compound, moved)
}

/// Uniformly scale every member of a group about the origin by `uniform`, plus `offset`.
pub(in crate::backend) fn scale_group_uniform(
    members: Vec<(String, BuiltShape)>,
    uniform: f64,
    offset: DVec3,
) -> (Shape, Vec<(String, BuiltShape)>) {
    let factors = DVec3::splat(uniform);
    let moved: Vec<(String, BuiltShape)> = members
        .into_iter()
        .map(|(name, inner)| {
            let input_shape = inner.shape.clone();
            let scaled = inner.shape.scaled_uniform(DVec3::ZERO, uniform);
            let shape = if offset == DVec3::ZERO {
                scaled
            } else {
                scaled.translated(offset)
            };
            let features = inner.features.scaled_uniform(DVec3::ZERO, uniform);
            let features = if offset == DVec3::ZERO {
                features
            } else {
                features.translated(offset)
            };
            let lineage = inner.lineage.through_transform(&input_shape, &shape, |part| {
                let s = part.scaled_uniform(DVec3::ZERO, uniform);
                if offset == DVec3::ZERO { s } else { s.translated(offset) }
            });
            let collisions = moved_collisions(inner.collisions, &|p| p * uniform + offset);
            let frame = inner.frame.scaled(factors, offset);
            let anchors = inner.anchors.scaled(factors, offset);
            (
                name,
                BuiltShape {
                    shape,
                    lineage,
                    features,
                    collisions,
                    frame,
                    anchors,
                    group: None,
                },
            )
        })
        .collect();
    let compound = compound_of(moved.iter().map(|(_, m)| &m.shape));
    (compound, moved)
}

/// Non-uniformly scale every member of a group by `factors`, plus `offset`.
pub(in crate::backend) fn scale_group_axes(
    members: Vec<(String, BuiltShape)>,
    factors: DVec3,
    offset: DVec3,
    id: NodeId,
    label: &str,
) -> Result<(Shape, Vec<(String, BuiltShape)>)> {
    let stretch = |shape: Shape| -> Option<Shape> {
        let scaled = shape.scaled_axes(factors)?;
        Some(if offset == DVec3::ZERO { scaled } else { scaled.translated(offset) })
    };
    let mut moved = Vec::with_capacity(members.len());
    for (name, inner) in members {
        let shape = stretch(inner.shape.clone()).ok_or_else(|| {
            anyhow::anyhow!(
                "node {id} ({label}) scales group member {name:?} by ({}, {}, {}), and OpenCASCADE's \
                 general transform could not convert it",
                factors.x,
                factors.y,
                factors.z
            )
        })?;
        let expected = inner.shape.signed_volume() * factors.x * factors.y * factors.z;
        let measured = shape.signed_volume();
        if (measured - expected).abs() > expected.abs() * 1e-4 + 1e-6 {
            bail!(
                "node {id} ({label}) scales group member {name:?} by ({}, {}, {}), and the kernel \
                 returned {measured:.3} mm³ where the scale makes {expected:.3} exactly",
                factors.x,
                factors.y,
                factors.z
            );
        }
        let features = TreatmentFeatures {
            generated: inner
                .features
                .generated
                .into_iter()
                .filter_map(|(chain, part)| Some((chain, stretch(part)?)))
                .collect(),
            resolved: inner.features.resolved,
        };
        let lineage = inner
            .lineage
            .through_transform(&inner.shape, &shape, |part| stretch(part.clone()).unwrap_or(part));
        let collisions = moved_collisions(inner.collisions, &|p| p * factors + offset);
        let frame = inner.frame.scaled(factors, offset);
        let anchors = inner.anchors.scaled(factors, offset);
        moved.push((
            name,
            BuiltShape {
                shape,
                lineage,
                features,
                collisions,
                frame,
                anchors,
                group: None,
            },
        ));
    }
    let compound = compound_of(moved.iter().map(|(_, m)| &m.shape));
    Ok((compound, moved))
}
