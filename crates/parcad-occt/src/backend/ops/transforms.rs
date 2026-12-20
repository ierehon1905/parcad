use crate::backend::*;

pub(in crate::backend) fn lower_mirror(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, normal: &V3) -> Result<BuiltShape> {
    Ok({
    // Reflection does not commute with translation either, so like a
    // rotation the child is built at the origin and moved afterwards.
    let inner = build_node(doc, *child, DVec3::ZERO)?;
    let n = v(*normal);
    if n.length_squared() < 1e-18 {
        bail!("node {id} ({label}) mirrors in a plane with a zero-length normal");
    }
    let n = n.normalize();
    breadcrumb(&format!(
        "mirror node {id} ({label}) in the plane with normal ({}, {}, {})",
        normal.x, normal.y, normal.z
    ));

    let reflect = |shape: Shape| {
        // `gp_Trsf::SetMirror` is bound for an *axis* only, which is a
        // half turn about a line rather than a reflection in a plane.
        // The reflection is that half turn composed with a point
        // inversion: -(2nn^T - I) = I - 2nn^T, the Householder matrix.
        // Both halves are already bound, and both are exact, so no
        // surface changes type.
        shape
            .scaled_uniform(DVec3::ZERO, -1.0)
            .rotated(DVec3::ZERO, n, std::f64::consts::PI)
    };

    let place = |shape: Shape| {
        if offset == DVec3::ZERO {
            shape
        } else {
            shape.translated(offset)
        }
    };

    let input_shape = inner.shape.clone();
    let shape = place(reflect(inner.shape));
    let features = TreatmentFeatures {
        generated: inner
            .features
            .generated
            .into_iter()
            .map(|(chain, shape)| (chain, place(reflect(shape))))
            .collect(),
        resolved: inner.features.resolved,
    };
    let lineage = inner
        .lineage
        .through_transform(&input_shape, &shape, |shape| place(reflect(shape)));
    let collisions = moved_collisions(inner.collisions, &|p| p - 2.0 * n.dot(p) * n + offset);
    BuiltShape {
        shape,
        lineage,
        features,
        collisions,
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_rotate(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, axis: &V3, degrees: &f64) -> Result<BuiltShape> {
    Ok({
    // Rotation does not commute with translation, so the accumulated
    // offset cannot be pushed through it the way it is everywhere else.
    // Build the child at the origin, turn it there, then move it.
    let inner = build_node(doc, *child, DVec3::ZERO)?;
    let dir = v(*axis);
    if dir.length_squared() < 1e-18 {
        bail!("node {id} ({label}) rotates about a zero-length axis");
    }
    breadcrumb(&format!(
        "rotate node {id} ({label}) {degrees}° about ({}, {}, {})",
        axis.x, axis.y, axis.z
    ));
    let input_shape = inner.shape.clone();
    let turned = inner
        .shape
        .rotated(DVec3::ZERO, dir.normalize(), degrees.to_radians());
    let shape = if offset == DVec3::ZERO {
        turned
    } else {
        turned.translated(offset)
    };
    let features = inner
        .features
        .rotated(DVec3::ZERO, dir.normalize(), degrees.to_radians());
    let features = if offset == DVec3::ZERO {
        features
    } else {
        features.translated(offset)
    };
    let axis_dir = dir.normalize();
    let radians = degrees.to_radians();
    let lineage = inner.lineage.through_transform(&input_shape, &shape, |shape| {
        let turned = shape.rotated(DVec3::ZERO, axis_dir, radians);
        if offset == DVec3::ZERO {
            turned
        } else {
            turned.translated(offset)
        }
    });
    let turn = glam::DQuat::from_axis_angle(axis_dir, radians);
    let collisions = moved_collisions(inner.collisions, &|p| turn * p + offset);
    BuiltShape {
        shape,
        lineage,
        features,
        collisions,
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_scale(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, by: &V3) -> Result<BuiltShape> {
    Ok({
    if by.x <= 0.0 || by.y <= 0.0 || by.z <= 0.0 {
        bail!(
            "node {id} ({label}) scales by ({}, {}, {}), and every factor must be \
             positive — a negative one is a reflection, which is mirror()",
            by.x,
            by.y,
            by.z
        );
    }
    let uniform = by.x;
    if (by.y - uniform).abs() > 1e-9 || (by.z - uniform).abs() > 1e-9 {
        // `gp_Trsf` is a similarity and cannot stretch one axis; the
        // general transform can, converting every surface to B-splines.
        let factors = v(*by);
        let inner = build_node(doc, *child, DVec3::ZERO)?;
        breadcrumb(&format!("scale node {id} ({label}) by {factors}"));
        let stretch = |shape: Shape| -> Option<Shape> {
            let scaled = shape.scaled_axes(factors)?;
            Some(if offset == DVec3::ZERO { scaled } else { scaled.translated(offset) })
        };
        let refused = || {
            anyhow::anyhow!(
                "node {id} ({label}) scales by ({}, {}, {}), and OpenCASCADE's general \
                 transform could not convert the {} underneath. Scale the primitives \
                 before combining or treating them",
                by.x,
                by.y,
                by.z,
                doc.node(*child).map(|n| op_name(&n.op)).unwrap_or("shape")
            )
        };
        let shape = stretch(inner.shape.clone()).ok_or_else(refused)?;
        // A linear map scales every volume by its determinant, exactly.
        let expected = inner.shape.signed_volume() * factors.x * factors.y * factors.z;
        let measured = shape.signed_volume();
        if (measured - expected).abs() > expected.abs() * 1e-4 + 1e-6 {
            bail!(
                "node {id} ({label}) scales by ({}, {}, {}), and the kernel returned \
                 {measured:.3} mm³ where the scale makes {expected:.3} exactly. \
                 Refused rather than shown; scale the primitives before combining \
                 or treating them",
                by.x,
                by.y,
                by.z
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
        return Ok(BuiltShape {
            shape,
            lineage,
            features,
            collisions,
        }
        .named(node.tag.as_deref()));
    }
    let inner = build_node(doc, *child, DVec3::ZERO)?;
    breadcrumb(&format!("scale node {id} ({label}) by {uniform}"));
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
    let lineage = inner.lineage.through_transform(&input_shape, &shape, |shape| {
        let scaled = shape.scaled_uniform(DVec3::ZERO, uniform);
        if offset == DVec3::ZERO {
            scaled
        } else {
            scaled.translated(offset)
        }
    });
    let collisions = moved_collisions(inner.collisions, &|p| p * uniform + offset);
    BuiltShape {
        shape,
        lineage,
        features,
        collisions,
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_offset(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, distance: &f64) -> Result<BuiltShape> {
    Ok({
    if *distance <= 0.0 {
        bail!(
            "node {id} ({label}) offsets inward by {distance} mm; the B-rep \
             backend only grows so far"
        );
    }

    // Growing a box is done in closed form rather than by asking OCCT
    // to offset it. The Minkowski sum of a cuboid with a ball of radius
    // r is the cuboid grown by r on every side with all twelve edges
    // rounded to r — not an approximation of the offset, the offset
    // itself. Preferred over the kernel's own thick-solid offset for a
    // concrete reason: that one returns a solid whose faces are
    // oriented inside-out, so a *later* offset silently runs the wrong
    // way. Measured — offsetting a 70x45x28 result inward by 2 mm
    // returns 74x49x32, growing where it should shrink. Filleting
    // produces a shape that offsets correctly afterwards, which matters
    // the moment anyone writes `.offset(3).shell(2)`.
    let (inner, inner_offset) = peel_translations(doc, *child, offset)?;
    if let Op::Cuboid { size } = &doc.node(inner)?.op {
        breadcrumb(&format!(
            "offset node {id} ({label}) by {distance} mm as a rounded box"
        ));
        let h = DVec3::new(
            size.x / 2.0 + distance,
            size.y / 2.0 + distance,
            size.z / 2.0 + distance,
        );
        let mut grown =
            AdHocShape::make_box_point_point(inner_offset - h, inner_offset + h).0;
        // Every edge, deliberately: on a box that is the whole boundary
        // of the rounded region, not a selection to get wrong.
        grown.fillet(*distance);
        // The fillet builder returns a compound wrapping the solid.
        // Left as a compound, the boolean in a later `shell` or `cut`
        // succeeds and produces nothing at all.
        return Ok(BuiltShape::untracked(grown.single_solid().unwrap_or(grown)).named(node.tag.as_deref()));
    }

    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "offsets", *child, &solid)?;
    let before = bbox(&solid.shape);

    breadcrumb(&format!("offset node {id} ({label}) by {distance} mm"));
    // A treated body arrives as a compound around its one solid, and
    // the thick-solid builder wants the solid itself.
    let input = solid.shape.single_solid().unwrap_or_else(|| solid.shape.clone());
    let grown = input.offset_surface(*distance);

    // The thick-solid offset of anything with a fillet on it comes
    // back with its faces oriented inward: right size, right shape,
    // and every later boolean treats it as the whole of space minus
    // the part, so a cut with it removes everything and a union with
    // it keeps nothing. The bounding box cannot see that;
    // `facing_outward` can, and turns it (shape healing does not).
    // Measured on `box(50,30,20).edges("|Z").fillet(5).offset(1)`,
    // which cut nothing out of a box until this was here.
    let Some(closed) = grown.closed_solid() else {
        bail!(
            "node {id} ({label}) offsets {} by {distance} mm, and the kernel's offset \
             of it did not close into one solid. That happens where two faces of the part \
             are closer than twice the offset, a slot or notch the grown faces would \
             close, and on combined or treated shapes. Offset by less, offset the \
             primitives before combining them, or draw the grown shape directly",
            op_phrase(&doc.node(*child)?.op)
        );
    };
    let grown = facing_outward(closed, &|| {
        format!("node {id} ({label})'s offset by {distance} mm")
    })?;

    let slip = offset_slip(before, bbox(&grown), *distance);
    if slip > SLIP_TOLERANCE_MM {
        bail!(
            "node {id} ({label}) offsets {} by {distance} mm, and the \
             kernel returned a shape {slip:.2} mm from where it must be. \
             OCCT's thick-solid offset is exact on a single primitive but \
             silently discards parts of a boolean result, so this is \
             refused rather than shown. Offset the primitives before \
             combining them",
            op_phrase(&doc.node(*child)?.op)
        );
    }
    if let Some(crossing) = self_crossing(&grown, None) {
        bail!(
            "node {id} ({label}) offsets {} by {distance} mm, and {crossing}. Where two \
             faces of the part are closer than twice the offset — a slot or a notch \
             narrower than that — the grown faces run through each other. Offset by \
             less, or draw the grown shape directly",
            op_phrase(&doc.node(*child)?.op)
        );
    }
    BuiltShape {
        shape: grown,
        lineage: EdgeLineage::default(),
        features: solid.features,
        collisions: solid.collisions,
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_shell(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, thickness: &f64, corners: &ShellCorners) -> Result<BuiltShape> {
    Ok({
    if *thickness <= 0.0 {
        bail!("node {id} ({label}) shells to {thickness} mm, which is not a wall");
    }
    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "shells", *child, &solid)?;
    let before = bbox(&solid.shape);

    // Hollow by subtracting a shrunken copy of yourself.
    //
    // OCCT's own `hollow` wants to be told which face to open and, given
    // none, shrinks the solid instead of hollowing it — measured: a
    // 64x39x22 box shelled by 2 mm comes back a *solid* 60x35x18 box.
    // That failure is the tool. A shrunken solid is exactly the cavity
    // this needs, so shelling is "the shape, minus itself moved inward",
    // which leaves the outer surface untouched by construction.
    breadcrumb(&format!(
        "shrink node {id} ({label}) by {thickness} mm to form the cavity"
    ));
    let what = op_phrase(&doc.node(*child)?.op);
    // The kernel hands back the inward offset of a boolean result as a
    // bare shell, which a boolean reads as nothing.
    let join = match corners {
        ShellCorners::Round => OffsetJoin::Arc,
        ShellCorners::Sharp => OffsetJoin::Intersection,
    };
    let Some(cavity) = solid.shape.clone().offset_surface_joined(-thickness, join).closed_solid() else {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the kernel's \
             inward offset of it did not close into a cavity. That happens where the \
             part is thinner than twice the wall or a round on it is tighter than the \
             wall, so the wall has nowhere to go. Thin the wall, or shell the pieces \
             before combining them"
        );
    };
    let cavity = facing_outward(cavity, &|| format!("node {id} ({label})'s cavity"))?;

    // The inward offset has the same silent-failure mode as the outward
    // one, and here it would be invisible: a lost body leaves the outer
    // shape correct and simply fails to hollow part of it. Check the
    // cavity itself, before it is subtracted and the evidence is gone.
    let slip = offset_slip(before, bbox(&cavity), -thickness);
    if slip > SLIP_TOLERANCE_MM {
        let corner = match corners {
            ShellCorners::Round => {
                ", where the round a shell puts in an inside corner has no room (corners: \"sharp\" keeps the corner instead)"
            }
            ShellCorners::Sharp => "",
        };
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the cavity's \
             extent is {slip:.2} mm off where a {thickness} mm shrink puts it: the \
             kernel dropped part of the shape. That happens at a step or lobe narrower \
             than the wall{corner}, and at a part combined from several solids: shell \
             the pieces before combining them"
        );
    }
    if let Some(crossing) = self_crossing(&cavity, None) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the cavity \
             the kernel made for it is wrong: {crossing}. Where the part is thinner than \
             twice the wall, the walls from either side run through each other. Thin the \
             wall, or thicken the part there"
        );
    }

    // What a shell is: the cavity lies `thickness` inside the part
    // everywhere. Sampled over the cavity's faces: every sample inside
    // the part and no nearer its boundary than `thickness` — a fold,
    // or a cavity reaching the outside, reads here, with where — and
    // with a round join no further either, since every point of that
    // offset is exactly `thickness` away; a sharp join runs its faces
    // past `thickness` into a corner, which is what it is for.
    let reach = thickness + 2.0 * SLIP_TOLERANCE_MM;
    let samples = cavity.face_grid(8);
    let states = solid.shape.classify_points(&samples, 1e-7);
    let mut nearest = solid.shape.nearest_boundary();
    let mut thinnest: Option<(f64, DVec3)> = None;
    let mut beyond: Option<DVec3> = None;
    for (p, state) in samples.iter().zip(states) {
        let depth = match state {
            PointState::Inside => nearest.nearest_within(*p, reach).map(|b| b.distance),
            _ => Some(0.0),
        };
        match depth {
            Some(d) if thinnest.is_none_or(|(t, _)| d < t) => thinnest = Some((d, *p)),
            None if beyond.is_none() => beyond = Some(*p),
            _ => {}
        }
    }
    if let Some((d, at)) = thinnest.filter(|(d, _)| *d < thickness - SLIP_TOLERANCE_MM) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the wall measures \
             {d:.3} mm near ({:.1}, {:.1}, {:.1}), thinner than asked: the kernel's \
             cavity is not the part stepped {thickness} mm inward there. Thin the wall, \
             or thicken the part there",
            at.x,
            at.y,
            at.z
        );
    }
    if let (ShellCorners::Round, Some(at)) = (corners, beyond) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the cavity lies more \
             than {reach:.2} mm inside the part near ({:.1}, {:.1}, {:.1}), where the wall \
             is {thickness} mm: the kernel's cavity is not the part stepped inward there. \
             Shell the pieces before combining them",
            at.x,
            at.y,
            at.z
        );
    }

    breadcrumb(&format!("hollow node {id} ({label})"));
    let hollowed = solid.shape.subtract(&cavity);
    // Outer faces keep their makers (and tags) through the subtraction;
    // newly created cavity faces have no prior maker, so sealing at `id`
    // attributes them solely to this shell node (and its own tag).
    let makers = FaceMakers::through([&solid.lineage.makers], |face| evolved_face(face, &hollowed));
    let by_source = solid
        .lineage
        .by_source
        .into_iter()
        .filter_map(|(source, edges)| {
            let evolved = evolve_edges(edges, &hollowed);
            (!evolved.is_empty()).then_some((source, evolved))
        })
        .collect();
    let hollow = hollowed.shape;
    // The cavity lies inside the part, so the hollow part holds the
    // difference of the two volumes, to the volume integral's own noise:
    // 2e-6 of the part on a revolved B-spline wall (docs/GOTCHAS.md,
    // "`shell` refused every revolved B-spline wall"). What is left to
    // catch here is a cut that removed nothing or too much.
    let (outer, inner, left) = (solid.shape.signed_volume(), cavity.signed_volume(), hollow.signed_volume());
    if !(inner > 0.0) || (left - (outer - inner)).abs() > 1e-4 * outer.abs() + 1e-3 {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm, and the result holds \
             {left:.3} mm³ where the part's {outer:.3} mm³ less its {inner:.3} mm³ cavity \
             is {:.3} mm³: the cut did not take the cavity out of the part cleanly. Thin \
             the wall, or shell the pieces before combining them",
            outer - inner
        );
    }
    BuiltShape {
        shape: hollow,
        lineage: EdgeLineage {
            by_source,
            solids_by_source: BTreeMap::new(),
            makers,
        }
        .unique(),
        features: solid.features,
        collisions: solid.collisions,
    }
    .named(node.tag.as_deref())
    })
}

