use crate::backend::*;

pub(in crate::backend) fn lower_split_at(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, level: &f64, over: &bool, up: &Option<V3>, seam: Option<&parcad_core::seam::Seam>) -> Result<BuiltShape> {
    Ok({
    let up = up.map_or(DVec3::Z, v);
    if !(up.is_finite() && up.length() > 1e-9) {
        bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
    }
    let up = up.normalize();
    if !level.is_finite() {
        bail!("node {id} ({label}) splits at height {level}, and a height is a number of mm: .splitAt(3)");
    }
    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "splits", *child, &solid)?;
    breadcrumb(&format!("split node {id} ({label}) at {level} mm"));
    let u = match seam {
        Some(seam) => across_the_seam(up, seam, id, label)?,
        None => up.cross(if up.x.abs() < 0.9 { DVec3::X } else { DVec3::Y }).normalize(),
    };
    let frame = [u, up.cross(u), up];
    let (lo, hi) = crate::stepped::in_frame(&solid.shape, frame[0], frame[1], up)
        .bounds_optimal()
        .ok_or_else(|| anyhow::anyhow!("node {id} ({label}) splits a shape with no extent"))?;
    // The plane is written in the node's own frame; the shape is built where its translations put it.
    let plane = level + offset.dot(up);
    if !(plane > lo.z + 1e-6 && plane < hi.z - 1e-6) {
        bail!(
            "node {id} ({label}) splits at height {level}, and the shape runs from {:.3} to {:.3} that way up: \
             the plane misses it and one side would be empty. Give a height between the two, \
             the one print_check names for the ceiling",
            lo.z - offset.dot(up),
            hi.z - offset.dot(up)
        );
    }
    let (tool, met) = match seam {
        None => {
            let beyond = crate::overhang::SPLIT_BEYOND_MM;
            let (from, to) = if *over { (plane, hi.z + beyond) } else { (lo.z - beyond, plane) };
            let tool = crate::overhang::slab(frame, ((lo.x, lo.y), (hi.x, hi.y)), from, to);
            let met = BooleanShape::common(&solid.shape, &tool);
            (tool, met)
        }
        Some(seam) => {
            let tool = under_the_seam(&solid.shape, frame, (lo, hi), plane, seam, *over).map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            let met = if *over { BooleanShape::cut_all(&solid.shape, [&tool]) } else { BooleanShape::common(&solid.shape, &tool) };
            (tool, met)
        }
    };
    if met.shape.faces().count() == 0 {
        bail!("node {id} ({label}) splits at height {level} and nothing lies {} the plane; give a height inside the shape", if *over { "over" } else { "under" });
    }
    let mut lineage = solid.lineage.through_boolean_all(vec![EdgeLineage::primitive(&tool, None)], &met, None, false);
    // A feature's solid is what it was before the split: nothing for a later cut to be measured against.
    lineage.solids_by_source.clear();
    let (shape, lineage) = unified_tracked(met.shape, lineage, &met.inputs);
    BuiltShape {
        shape,
        lineage,
        features: solid.features,
        collisions: solid.collisions,
        frame: KernelAnchor::at(offset),
        anchors: KernelAnchors::default(),
        group: None,
    }
    .named(node.tag.as_deref())
    })
}

/// The direction across the cut face: out of the plane, across and along the
/// walls are right-handed, so `[out, across]` reads as `[x, y]` for a cut along x.
fn across_the_seam(up: DVec3, seam: &parcad_core::seam::Seam, id: NodeId, label: &str) -> Result<DVec3> {
    let depth = seam.depth.map_or(DVec3::Z, v);
    if !(depth.is_finite() && depth.length() > 1e-9) {
        bail!("node {id} ({label})'s seam prints up ({}, {}, {}), which points nowhere", depth.x, depth.y, depth.z);
    }
    let depth = depth.normalize();
    // `up` as a reply writes it has three decimals; the walls are squared to the cut.
    if depth.dot(up).abs() > 2e-3 {
        bail!(
            "node {id} ({label}) cuts along ({}, {}, {}) with a seam, and the part prints up ({}, {}, {}): a seam's walls stand up \
             on the bed, so it cuts sideways only. Cut with up: \"x\" or \"y\", or turn the part with .printedUp(\"+x\") so the cut stands on the bed",
            up.x, up.y, up.z, depth.x, depth.y, depth.z
        );
    }
    Ok(depth.cross(up).normalize())
}

/// The prism holding everything under the seam, stepped back by its gap for
/// the side under it; `frame` is across, along the walls, and out of the plane.
fn under_the_seam(shape: &Shape, frame: [DVec3; 3], (lo, hi): (DVec3, DVec3), plane: f64, seam: &parcad_core::seam::Seam, over: bool) -> Result<Shape> {
    let [across, depth, up] = frame;
    let beyond = crate::overhang::SPLIT_BEYOND_MM;
    let centre = (lo + hi) / 2.0;
    let sheet = opencascade::surfacing::plane_face(across * centre.x + depth * centre.y + up * plane, up, (hi - lo).length() / 2.0 + beyond)
        .map_err(|e| anyhow::anyhow!(e))?;
    let mut faces: Vec<[f64; 2]> = BooleanShape::common(&sheet, shape)
        .shape
        .faces()
        .filter_map(|face| crate::stepped::in_frame(&Shape::from(face), across, depth, up).bounds_optimal())
        .map(|(low, high)| [low.x, high.x])
        .collect();
    faces.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut stretches: Vec<[f64; 2]> = Vec::new();
    for face in faces {
        match stretches.last_mut() {
            Some(last) if face[0] <= last[1] + 1e-6 => last[1] = last[1].max(face[1]),
            _ => stretches.push(face),
        }
    }
    let (Some(first), Some(last)) = (stretches.first(), stretches.last()) else {
        bail!("the plane cuts no face of the shape");
    };
    let middle = (first[0] + last[1]) / 2.0;
    let centred: Vec<[f64; 2]> = stretches.iter().map(|s| s.map(|a| a - middle)).collect();
    note(&format!("a seam across {centred:.3?} about {middle:.3} mm"));
    let beside = (hi.x - middle).max(middle - lo.x);
    let region = seam.region(&centred, beside, plane - lo.z).map_err(|e| anyhow::anyhow!(e))?;
    let at = |along: f64| move |[out, a]: [f64; 2]| across * (a + middle) + up * (plane + out) + depth * along;
    let (from, to) = (lo.y - beyond, hi.y + beyond);
    let (bottom, top) = match &region.under_with_gap {
        Some(stepped) if !over => (stepped_seam_wire(stepped, at(from))?, stepped_seam_wire(stepped, at(to))?),
        _ => {
            let (bottom, fitted) = section_wire_fitted(&region.under, at(from), "seam")?;
            checked_face(&region.under, &bottom, &fitted, "seam")?;
            (bottom, section_wire(&region.under, at(to), "seam")?)
        }
    };
    // Ruled between its two ends, as a curved extrude is, for the volume integral's sake: see `lower_extrude`.
    let prism = Shape::loft_through(&[LoftProfile::Wire(&bottom), LoftProfile::Wire(&top)], true).map_err(|e| anyhow::anyhow!(e))?;
    facing_outward(prism.single_solid().unwrap_or(prism), &|| "the seam's prism".to_owned())
}

pub(in crate::backend) fn lower_piece(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, index: &usize, of: &usize) -> Result<BuiltShape> {
    Ok({
    let whole = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "takes a piece of", *child, &whole)?;
    breadcrumb(&format!("take piece {} of {of} from node {child} for node {id} ({label})", index + 1));
    let mut solids: Vec<(DVec3, Shape)> = whole
        .shape
        .solids()
        .into_iter()
        .map(|solid| {
            let (lo, hi) = bbox(&solid);
            ((lo + hi) / 2.0, solid)
        })
        .collect();
    if solids.len() != *of || index >= of {
        let fix = match solids.len() {
            1 => "use the shape as it is, without .pieces()".to_owned(),
            n => format!("write .pieces({n})"),
        };
        bail!("node {id} ({label}) asks for {of} pieces, and the shape is in {}: {fix}", solids.len());
    }
    // Along x, then y, then z, by each piece's centre to the micron: an order the author can read off the part.
    let key = |c: &DVec3| [(c.x * 1e3).round(), (c.y * 1e3).round(), (c.z * 1e3).round()];
    solids.sort_by(|a, b| {
        let (ka, kb) = (key(&a.0), key(&b.0));
        ka[0].total_cmp(&kb[0]).then(ka[1].total_cmp(&kb[1])).then(ka[2].total_cmp(&kb[2]))
    });
    let shape = solids.swap_remove(*index).1;
    let lineage = whole.lineage.restricted_to(&shape);
    BuiltShape {
        shape,
        lineage,
        features: whole.features,
        collisions: whole.collisions,
        frame: KernelAnchor::at(offset),
        anchors: KernelAnchors::default(),
        group: None,
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_fillet(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, radius: &f64, target: &EdgeTarget, recipe: &FilletRecipe) -> Result<BuiltShape> {
    Ok({
    if *radius <= 0.0 {
        bail!("node {id} ({label}) fillets by {radius} mm, which is not a radius");
    }
    if recipe.corner != FilletCorner::RollingBall {
        bail!(
            "node {id} ({label}) requests fillet corner \"setback\", but the exact backend \
             currently supports only \"rollingBall\"",
        );
    }
    let (continuity, verb) = match recipe.continuity {
        FilletContinuity::Tangent if recipe.reach.is_some() => bail!(
            "node {id} ({label}) fillets by {radius} mm with a reach, which a fillet's circle does not have: \
             write smooth({radius}, {{ reach }}), or leave the reach out"
        ),
        FilletContinuity::Tangent => (BlendContinuity::Tangent, "fillets"),
        FilletContinuity::Curvature => {
            let reach = recipe.reach.unwrap_or(FilletRecipe::REACH);
            if !FilletRecipe::REACHES.contains(&reach) {
                bail!(
                    "node {id} ({label}) smooths by {radius} mm with reach {reach}, and reach is {} to {}: how many times \
                     further from the edge than fillet({radius}) the blend starts. Leave it out for {}, one even bend",
                    FilletRecipe::REACHES.start(), FilletRecipe::REACHES.end(), FilletRecipe::REACH
                );
            }
            (BlendContinuity::Curvature { reach }, "smooths")
        }
    };
    let mut solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, verb, *child, &solid)?;
    let selected = select_edge_target(doc, &solid.shape, target, &solid.lineage, id, label)?;
    let count = selected.report.edges;
    solid.features.add_resolved(selected.report.clone());
    if matches!(continuity, BlendContinuity::Curvature { .. }) {
        if let Some(corner) = smoothed_corner(&selected.edges) {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and {corner}. \
                 A curvature-continuous blend has no corner patch where three or more of \
                 its edges meet: the kernel's would leave the corner 2.8° off tangent, \
                 measured. Smooth edges that run face to face, and fillet() the ones \
                 that meet at a corner."
            );
        }
    }
    breadcrumb(&format!(
        "{verb} node {id} ({label}) {radius} mm on {count} selected edge(s)"
    ));
    let kind = TreatmentKind::Fillet(*radius, continuity);
    if let Some(built) = treat_before_cuts(doc, node, id, label, *child, kind, target, &selected, offset)? {
        return Ok(built);
    }
    apply_treatment(doc, node.tag.as_deref(), id, label, kind, solid, &selected)?
    })
}

pub(in crate::backend) fn lower_chamfer(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, distance: &f64, target: &EdgeTarget, recipe: &parcad_core::graph::ChamferRecipe, unequal: &Option<ChamferLegs>) -> Result<BuiltShape> {
    Ok({
    if !(distance.is_finite() && *distance > 0.0) {
        bail!("node {id} ({label}) chamfers by {distance} mm, which is not a distance");
    }
    if let Some(legs) = unequal {
        let call = format!("node {id} ({label}) chamfers by {distance} mm {}", legs.written());
        match (legs.other, legs.angle) {
            (Some(other), None) if other.is_finite() && other > 0.0 => {}
            (None, Some(angle)) if angle > 0.0 && angle < 180.0 => {}
            (Some(other), None) => bail!("{call}, and an `other` of {other} mm is not a distance: give the leg on each edge's other face, above zero"),
            (None, Some(angle)) => bail!(
                "{call}, and {angle}° is not an angle a bevel can make with the face its distance lies on: \
                 give one above 0° and below the turn between the edge's two faces, 90° on a square edge"
            ),
            (Some(_), Some(_)) => bail!("{call}, and `other` and `angle` each fix the bevel on their own: keep one of the two"),
            (None, None) => bail!(
                "{call}, which names the face its distance lies on and nothing for the face across the edge: \
                 add other: <mm>, or angle: <degrees>"
            ),
        }
    }
    if recipe.corner != ChamferCorner::Chamfer {
        let corner = match recipe.corner {
            ChamferCorner::Chamfer => "chamfer",
            ChamferCorner::Miter => "miter",
            ChamferCorner::Blend => "blend",
        };
        bail!(
            "node {id} ({label}) requests chamfer corner {corner:?}, but the exact backend currently supports only \"chamfer\"",
        );
    }
    let mut solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "chamfers", *child, &solid)?;
    let selected = select_edge_target(doc, &solid.shape, target, &solid.lineage, id, label)?;
    let count = selected.report.edges;
    solid.features.add_resolved(selected.report.clone());
    breadcrumb(&format!(
        "chamfer node {id} ({label}) {distance} mm on {count} selected edge(s)"
    ));
    let kind = TreatmentKind::Chamfer(*distance, unequal.as_ref());
    if let Some(built) = treat_before_cuts(doc, node, id, label, *child, kind, target, &selected, offset)? {
        return Ok(built);
    }
    apply_treatment(doc, node.tag.as_deref(), id, label, kind, solid, &selected)?
    })
}

