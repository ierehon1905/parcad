use crate::backend::*;

mod group;
mod joints;
mod select_body;
mod shapes;
mod shell;
mod transforms;
mod treatments;

pub(in crate::backend) use group::{
    combined_bounds_optimal, mirror_group, scale_group_axes, scale_group_uniform,
    transform_group_rigid, transform_single_rigid,
};
pub(in crate::backend) use shapes::{profile_axes, sweep_spine_wire};

/// Build one node and seal which nodes made each of its faces: what its
/// children's faces became keeps their chains, now ending here, and a face
/// no history accounts for was made here. Every treatment record's chain
/// ends here too.
pub(in crate::backend) fn build_node_afresh(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
    let mut built = match moved_from_origin(doc, id, offset) {
        Some(built) => built?,
        None => lower_node(doc, id, offset).map_err(|refusal| named_at(doc, id, refusal))?,
    };
    built.lineage.makers = built.lineage.makers.sealed(id, &built.shape);
    built.features = built.features.extended(&[id]);
    if let Some(ref mut members) = built.group {
        for (_, member) in members.iter_mut() {
            member.lineage.makers = std::mem::take(&mut member.lineage.makers).sealed(id, &member.shape);
            member.features = std::mem::take(&mut member.features).extended(&[id]);
        }
    }
    Ok(built)
}

/// A leaf `lower_node` builds at the origin and then moves to `offset`, built
/// through the cache at the origin and moved: the same solid moved the same
/// way, so a letter, a patterned boss or a part an edit moved is built once
/// wherever it stands. `None` where the fresh build is the way: at the origin,
/// for any other op, with no cache serving `doc`, and for a sweep the origin
/// refused, whose refusal names points of its path where it stands.
pub(in crate::backend) fn moved_from_origin(doc: &Doc, id: NodeId, offset: DVec3) -> Option<Result<BuiltShape>> {
    if offset == DVec3::ZERO {
        return None;
    }
    let node = doc.node(id).ok()?;
    let sweep = matches!(node.op, Op::Sweep { .. });
    let moved = sweep || matches!(node.op, Op::Revolve { .. } | Op::Torus { .. } | Op::Extrude { .. } | Op::Loft { .. } | Op::Thread { .. });
    if !moved || build_key(doc, id).is_none() {
        return None;
    }
    match build_node(doc, id, DVec3::ZERO) {
        Ok(origin) => Some(Ok(BuiltShape::primitive(origin.shape.translated(offset), node.tag.as_deref()).with_frame(KernelAnchor::at(offset)))),
        Err(_) if sweep => None,
        Err(refusal) => Some(Err(refusal)),
    }
}

/// `refusal`, named by `id` when it names no node yet: the host turns a node
/// into the script line that wrote it, and a refusal without one points nowhere.
pub(in crate::backend) fn named_at(doc: &Doc, id: NodeId, refusal: anyhow::Error) -> anyhow::Error {
    if format!("{refusal:#}").contains("node ") {
        return refusal;
    }
    let label = doc.node(id).ok().and_then(|node| node.tag.as_deref()).unwrap_or("untagged");
    refusal.context(format!("node {id} ({label})"))
}

/// Lower one node onto the kernel, with `offset` accumulated from enclosing
/// translations.
///
/// Translation is carried down and applied at the primitives rather than moving
/// finished shapes. `set_global_translation` *replaces* a shape's location, so
/// nested translations would silently lose all but the innermost; pushing the
/// offset down side-steps that, and is valid because translation commutes with
/// the booleans. It does *not* commute with rotation or scaling, so those two
/// build their child at the origin and move the result afterwards.
pub(in crate::backend) fn lower_node(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
    let node = doc.node(id)?;
    let label = node.tag.as_deref().unwrap_or("untagged");

    Ok(match &node.op {
        Op::Cuboid { size } => {
            breadcrumb(&format!("cuboid node {id} ({label})"));
            if [size.x, size.y, size.z].iter().any(|side| !side.is_finite() || *side == 0.0) {
                bail!(
                    "node {id} ({label}) is a box of {} x {} x {} mm, and a size of zero makes no solid: give it three sizes that are not zero",
                    size.x, size.y, size.z
                );
            }
            let h = DVec3::new(size.x / 2.0, size.y / 2.0, size.z / 2.0);
            BuiltShape::primitive(
                AdHocShape::make_box_point_point(offset - h, offset + h).0,
                node.tag.as_deref(),
            )
            .with_frame(KernelAnchor::at(offset))
        }

        Op::Cylinder { r, h } => {
            breadcrumb(&format!("cylinder node {id} ({label})"));
            if !(r.is_finite() && *r > 0.0 && h.is_finite() && *h > 0.0) {
                bail!("node {id} ({label}) is a cylinder of radius {r} mm and height {h} mm, and both must be above zero");
            }
            // OCCT builds a cylinder up from its base; the graph centres it.
            let base = offset - DVec3::new(0.0, 0.0, h / 2.0);
            BuiltShape::primitive(
                AdHocShape::make_cylinder(base, *r, *h).0,
                node.tag.as_deref(),
            )
            .with_frame(KernelAnchor::at(offset))
        }

        Op::Translate { child, by } => {
            build_node(doc, *child, offset + v(*by))?.named(node.tag.as_deref())
        }

        // Reached only as the root, and only from callers that want the
        // whole part as one shape — `check_fit`'s two operands. The worker
        // goes through `build_part`, which keeps each body as well.
        Op::Bodies { bodies } => {
            let built = build_bodies(doc, bodies, offset)?;
            let mut features = TreatmentFeatures::default();
            let mut collisions = Vec::new();
            for (_, body) in &built {
                features.extend(body.features.clone());
                collisions.extend(body.collisions.clone());
            }
            BuiltShape {
                shape: compound_of(
                    built.iter().zip(bodies).filter(|(_, named)| !named.reference).map(|((_, body), _)| &body.shape),
                ),
                lineage: EdgeLineage::default(),
                features,
                collisions,
                frame: KernelAnchor::at(offset),
                anchors: KernelAnchors::default(),
                group: None,
            }
        }

        Op::Group { bodies } => group::lower_group(doc, node, id, label, offset, bodies)?,
        Op::GroupMember { group: group_id, name } => {
            group::lower_group_member(doc, node, id, label, offset, *group_id, name)?
        }

        Op::Union { children, blend } => {
            let Some((&first, rest)) = children.split_first() else {
                bail!("union at node {id} ({label}) has no children");
            };
            let base = build_node(doc, first, offset)?;
            if rest.is_empty() {
                return Ok(base);
            }
            let others = rest
                .iter()
                .map(|&c| build_node(doc, c, offset))
                .collect::<Result<Vec<_>>>()?;
            for (&c, built) in children.iter().zip(std::iter::once(&base).chain(&others)) {
                surfaces::require_solid(doc, id, label, "unions", c, built)?;
            }
            breadcrumb(&format!("union node {id} ({label}) of nodes {children:?}"));
            let anchors = KernelAnchors::merged(
                std::iter::once(base.anchors.clone()).chain(others.iter().map(|b| b.anchors.clone())),
            );
            let inputs: Vec<Shape> = std::iter::once(&base).chain(&others).map(|b| b.shape.clone()).collect();
            let joined = boolean_in_layers(base, others, false, node.tag.as_deref());
            let (shape, lineage) = if *blend > 0.0 {
                // Checked before the blend, which may take material off a convex seam.
                require_inputs_kept(doc, id, label, children, &inputs, &joined.shape, &joined.alerts)?;
                breadcrumb(&format!(
                    "fillet {blend} mm on edges created by union at node {id} ({label})"
                ));
                // The edges a boolean creates are exactly the seam, which is
                // what `blend` names in the graph.
                let (shape, lineage) = blend_seam(
                    doc,
                    &joined.shape,
                    &joined.seam,
                    joined.lineage,
                    *blend,
                    &format!("node {id} ({label}) unions {}", nodes_phrase(doc, rest)),
                    &format!("union at node {id}"),
                    SeamOf::Union,
                )?;
                unified_tracked(shape, lineage, &joined.inputs)
            } else {
                let (shape, lineage) = unified_tracked(joined.shape, joined.lineage, &joined.inputs);
                require_inputs_kept(doc, id, label, children, &inputs, &shape, &joined.alerts)?;
                (shape, lineage)
            };
            BuiltShape {
                shape,
                lineage,
                features: joined.features,
                collisions: joined.collisions,
                frame: KernelAnchor::at(offset),
                anchors,
                group: None,
            }
        }

        Op::Difference { base, tools, blend } => {
            let acc = build_node(doc, *base, offset)?;
            if tools.is_empty() {
                return Ok(acc);
            }
            let cutters = tools
                .iter()
                .map(|&t| build_node(doc, t, offset))
                .collect::<Result<Vec<_>>>()?;
            cut_node(doc, id, label, node.tag.as_deref(), *base, tools, *blend, offset, acc, cutters)?
        }

        Op::Intersection { children, blend } => {
            let mut it = children.iter().copied();
            let first = it.next().ok_or_else(|| {
                anyhow::anyhow!("intersection at node {id} ({label}) has no children")
            })?;
            let mut acc = build_node(doc, first, offset)?;
            surfaces::require_solid(doc, id, label, "intersects", first, &acc)?;

            if *blend > 0.0 {
                bail!(
                    "node {id} ({label}) blends an intersection, which the B-rep \
                     backend does not build yet. Intersect without a blend, then \
                     select the edges where the two meet and fillet() them"
                );
            }
            for c in it {
                let other = build_node(doc, c, offset)?;
                surfaces::require_solid(doc, id, label, "intersects", c, &other)?;
                breadcrumb(&format!("intersect node {id} ({label}) with node {c}"));
                let (a0, a1) = bbox(&acc.shape);
                let (b0, b1) = bbox(&other.shape);
                let met = BooleanShape::common(&acc.shape, &other.shape);
                let which = format!("node {id} ({label}) intersects node {c}");
                require_common_made(&which, &acc.shape, &other.shape, &met.shape)?;
                // Two solids with nothing in common intersect to nothing, and
                // an empty solid is not a part. Said here, with both extents,
                // rather than as "no faces" three stages later: when the
                // question was whether two bodies interfere, this is the
                // answer, and it is zero.
                if met.shape.faces().count() == 0 {
                    bail!(
                        "node {id} ({label}) intersects node {c}, and the two share no \
                         volume: x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2} against \
                         x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2} meet nowhere, so \
                         their common solid is empty and their interference is 0 mm³. \
                         If this was a fit check, that is its answer and the fit is \
                         clear; a part needs material, so move one of them",
                        a0.x, a1.x, a0.y, a1.y, a0.z, a1.z, b0.x, b1.x, b0.y, b1.y, b0.z, b1.z
                    );
                }
                let mut features = acc.features;
                features.extend(other.features);
                let mut collisions = acc.collisions;
                collisions.extend(other.collisions);
                let mut anchors = acc.anchors;
                anchors.merge(other.anchors);
                let mut lineage = acc.lineage.through_boolean_all(vec![other.lineage], &met, None, false);
                // A feature's solid is what it was before this clipped it: nothing for a later cut to be measured against.
                lineage.solids_by_source.clear();
                let (shape, lineage) = unified_tracked(met.shape, lineage, &met.inputs);
                acc = BuiltShape {
                    shape,
                    lineage,
                    features,
                    collisions,
                    frame: KernelAnchor::at(offset),
                    anchors,
                    group: None,
                };
            }
            acc.named(node.tag.as_deref())
        }

        Op::Sphere { r } => {
            breadcrumb(&format!("sphere node {id} ({label})"));
            if !(r.is_finite() && *r > 0.0) {
                bail!("node {id} ({label}) is a sphere of radius {r} mm, and a radius must be above zero");
            }
            BuiltShape::primitive(AdHocShape::make_sphere(offset, *r).0, node.tag.as_deref())
                .with_frame(KernelAnchor::at(offset))
        }

        Op::Revolve { profile } => shapes::lower_revolve(node, id, label, offset, profile)?.with_frame(KernelAnchor::at(offset)),
        Op::Torus { major, minor, sweep } => shapes::lower_torus(node, id, label, offset, major, minor, sweep)?.with_frame(KernelAnchor::at(offset)),
        Op::Extrude { profile, holes, height, draft } => {
            shapes::lower_extrude(node, id, label, offset, profile, holes, height, draft)?
                .with_frame(KernelAnchor::at(offset))
        }
        Op::Loft { sections, smooth, wall } => shapes::lower_loft(node, id, label, offset, sections, smooth, wall)?.with_frame(KernelAnchor::at(offset)),
        Op::Sweep { profile, circle, path, bend, helix, spline, taper } => {
            shapes::lower_sweep(node, id, label, offset, profile, circle, path, bend, helix, spline, taper)?.with_frame(KernelAnchor::at(offset))
        }
        Op::Thread { diameter, pitch, from, to, hand, shift, bottom, top } => {
            shapes::lower_thread(node, id, label, offset, diameter, pitch, from, to, hand, shift, bottom, top)?.with_frame(KernelAnchor::at(offset))
        }
        Op::Mirror { child, normal } => transforms::lower_mirror(doc, node, id, label, offset, child, normal)?,
        Op::Rotate { child, axis, degrees } => transforms::lower_rotate(doc, node, id, label, offset, child, axis, degrees)?,
        Op::Scale { child, by } => transforms::lower_scale(doc, node, id, label, offset, child, by)?,
        Op::Place { child, target, anchor } => lower_place(doc, node, id, label, offset, *child, target, anchor)?,
        Op::DefineAnchor { child, name, frame } => lower_define_anchor(doc, node, id, label, offset, *child, name, frame)?,
        Op::Offset { child, distance } => transforms::lower_offset(doc, node, id, label, offset, child, distance)?,
        Op::Shell { child, thickness, corners, open } => {
            shell::lower_shell(doc, node, id, label, offset, child, thickness, corners, open)?
        }
        Op::BridgeHoles { child, layer, up, on } => dfm::lower_bridge_holes(doc, node, id, label, offset, child, layer, up, on)?,
        Op::TeardropHoles { child, flat, up, on } => dfm::lower_teardrop_holes(doc, node, id, label, offset, child, flat, up, on)?,
        Op::SplitAt { child, level, over, up, seam, pins } => {
            let side = treatments::lower_split_at(doc, node, id, label, offset, child, level, over, up, seam.as_ref())?;
            match pins {
                Some(pins) if seam.is_none() => joints::with_pin_holes(doc, node, id, label, offset, *child, *level, *up, pins, side)?,
                Some(_) => bail!("node {id} ({label}) cuts along a seam and asks for pins: a seam locks by itself, so leave one of the two out"),
                None => side,
            }
        }
        Op::Pin { child, level, up, pins, index } => joints::lower_pin(doc, node, id, label, offset, *child, *level, *up, pins, *index)?,
        Op::Mark { child, mark, out, toward, deep } => joints::lower_mark(doc, node, id, label, offset, *child, *mark, *out, *toward, *deep)?,
        Op::StepIn { child, gap, up } => joints::lower_step_in(doc, node, id, label, offset, *child, *gap, *up)?,
        Op::PocketFor { child, up } => joints::lower_pocket_for(doc, node, id, label, offset, *child, *up)?,
        Op::Piece { child, index, of } => treatments::lower_piece(doc, node, id, label, offset, child, index, of)?,
        Op::SelectBody { child, selector } => select_body::lower_select_body(doc, node, id, label, offset, *child, selector)?,
        Op::SurfaceExtrude { curve, closed, height } => surfaces::surface_extrude(node, id, offset, curve, *closed, *height)?.with_frame(KernelAnchor::at(offset)),
        Op::SurfaceRevolve { curve, closed, degrees } => surfaces::surface_revolve(node, id, offset, curve, *closed, *degrees)?.with_frame(KernelAnchor::at(offset)),
        Op::SurfaceLoft { sections, closed, smooth } => surfaces::surface_loft(node, id, offset, sections, *closed, *smooth)?.with_frame(KernelAnchor::at(offset)),
        Op::SurfaceSweep { curve, closed, path, bend, helix, spline } => {
            surfaces::surface_sweep(node, id, offset, curve, *closed, path, *bend, helix.as_ref(), spline)?.with_frame(KernelAnchor::at(offset))
        }
        Op::Patch { child, selector, expect, tangent } => {
            surfaces::patch(doc, node, id, offset, *child, selector, expect.as_ref(), *tangent)?.with_frame(KernelAnchor::at(offset))
        }
        Op::Stitch { children, tolerance, solid } => surfaces::stitch(doc, node, id, offset, children, *tolerance, *solid)?,
        Op::Trim { child, tool, plane, keep } => surfaces::trim(doc, node, id, offset, *child, *tool, plane.as_ref(), *keep)?,
        Op::Thicken { child, thickness, side } => surfaces::thicken(doc, node, id, offset, *child, *thickness, *side)?,
        Op::OffsetSurface { child, distance } => surfaces::offset_surface(doc, node, id, offset, *child, *distance)?,
        Op::Fillet { child, radius, target, recipe } => {
            treatments::lower_fillet(doc, node, id, label, offset, child, radius, target, recipe)?
        }
        Op::Chamfer { child, distance, target, recipe, unequal } => {
            treatments::lower_chamfer(doc, node, id, label, offset, child, distance, target, recipe, unequal)?
        }
    })
}
