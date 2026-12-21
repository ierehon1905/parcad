use crate::backend::*;

pub(in crate::backend) fn lower_bridge_holes(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, layer: &f64, up: &Option<V3>, on: &[String]) -> Result<BuiltShape> {
    Ok({
    if !(layer.is_finite() && *layer > 0.0 && *layer <= 1.0) {
        bail!(
            "node {id} ({label}) steps by {layer} mm a layer, and a layer is the printer's \
             layer height: above 0 and at most 1 mm, 0.2 for most prints"
        );
    }
    let up = up.map_or(DVec3::Z, v);
    if !(up.is_finite() && up.length() > 1e-9) {
        bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
    }
    let up = up.normalize();
    let call = node.op.print_trick_call().unwrap_or_default();
    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "bridges the holes of", *child, &solid)?;
    refuse_unknown_trick_tags(doc, id, label, &call, on, &solid)?;
    breadcrumb(&format!("find the ceilings node {id} ({label}) steps over"));
    let tags = face_tags_in_order(doc, &solid);
    let steps = crate::stepped::steps(&solid.shape, up, *layer, &tags, on);
    let two = 2.0 * layer;
    let place = |p: DVec3| {
        let p = (p * 100.0).round() / 100.0 + DVec3::ZERO;
        format!("({:.2}, {:.2}, {:.2})", p.x, p.y, p.z)
    };
    let quoted = |tags: &[String]| tags.iter().map(|t| js_string(t)).collect::<Vec<_>>().join(", ");
    if let Some(tag) = on.iter().find(|tag| !steps.named.contains(tag)) {
        let faces = tags.iter().filter(|carried| carried.contains(tag)).count();
        bail!(
            "node {id} ({label}) {call} cannot step what on names: {} names {faces} face{} and no hole \
             opening up out of a flat ceiling that faces down printed up {}. Tag the cutter of the hole, or of \
             the pocket whose ceiling it opens out of, or name the way the body prints: .printedUp() on the \
             body, or {{ up }} here",
            js_string(tag),
            if faces == 1 { "" } else { "s" },
            crate::perceive::axis_name(up.to_array())
        );
    }
    if let Some((naming, at)) = steps.named_left.first() {
        bail!(
            "node {id} ({label}) {call} cannot step what on names: the hole {} names{} at {} is not open \
             straight up out of its ceiling for {two} mm, two layers: its roof is thinner than that, or it \
             narrows. Thicken the roof, or step by a thinner layer: {{ layer: {} }}",
            quoted(naming),
            if steps.named_left.len() > 1 { format!(", the first of {}", steps.named_left.len()) } else { String::new() },
            place(*at),
            layer / 2.0
        );
    }
    if let Some((naming, at, other, others_tags)) = steps.crossed.first() {
        let name_it = match others_tags.as_slice() {
            [] => "tag its cutter and name it too".to_string(),
            [one] => format!("name it too, by its tag {}", js_string(one)),
            many => format!("name it too, by one of its tags {}", quoted(many)),
        };
        bail!(
            "node {id} ({label}) {call} cannot step what on names: the slot over the hole {} names at {} runs \
             through the hole at {}, which on does not name. Holes side by side along the strands share one \
             slot; {name_it}, or step neither",
            quoted(naming),
            place(*at),
            place(*other)
        );
    }
    if steps.tools.is_empty() {
        let left = match steps.left.first() {
            Some(at) => format!(
                "; {} hole(s) in a ceiling were left as drawn, the first at ({:.2}, {:.2}, {:.2}): \
                 not open straight up for {two} mm, two layers",
                steps.left.len(),
                at.x,
                at.y,
                at.z
            ),
            None => String::new(),
        };
        bail!(
            "node {id} ({label}) found no hole to step over: printed up ({}, {}, {}), no flat \
             ceiling facing down has a hole opening up out of it{left}. Take .bridgeHoles() off, \
             or name the way the body prints: .bridgeHoles({{ up: \"-z\" }})",
            up.x, up.y, up.z
        );
    }
    breadcrumb(&format!("cut the steps of node {id} ({label}) over {} hole(s)", steps.stepped));
    let before = solid.shape.signed_volume();
    let frame = solid.frame;
    let anchors = solid.anchors.clone();
    // Only under `on`: a plain call keeps the lineage it always had, so a saved check on a tag reads the same.
    let tools: Vec<BuiltShape> = steps.tools.into_iter().map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags })).collect();
    let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
    let (shape, lineage) = unified_tracked(cut.shape, cut.lineage);
    // A step is cut in material: less taken than the steps hold is a
    // roof thinner than two layers, or another cut inside them.
    let took = before - shape.signed_volume();
    if (took - steps.takes_mm3).abs() > 1e-6 * before.abs() + 1e-4 {
        bail!(
            "node {id} ({label}) stepped over {} hole(s) and took {took:.4} mm³ where its steps \
             hold {:.4} mm³: the material over a ceiling is not solid for {two} mm, two layers, \
             round its holes. Thicken the roof the holes pass through to more than that, or \
             step by a thinner layer",
            steps.stepped,
            steps.takes_mm3
        );
    }
    BuiltShape { shape, lineage, features: cut.features, collisions: cut.collisions, frame, anchors }
    })
}

pub(in crate::backend) fn lower_teardrop_holes(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, flat: &bool, up: &Option<V3>, on: &[String]) -> Result<BuiltShape> {
    Ok({
    let up = up.map_or(DVec3::Z, v);
    if !(up.is_finite() && up.length() > 1e-9) {
        bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
    }
    let up = up.normalize();
    let call = node.op.print_trick_call().unwrap_or_default();
    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "points the holes of", *child, &solid)?;
    refuse_unknown_trick_tags(doc, id, label, &call, on, &solid)?;
    breadcrumb(&format!("find the holes node {id} ({label}) points the roofs of"));
    let tags = face_tags_in_order(doc, &solid);
    let holes = crate::teardrop::holes(&solid.shape, up, *flat, &tags);
    if !on.is_empty() {
        for tag in on {
            let kinds = || -> Vec<String> {
                let described = crate::perceive::describe_faces(&solid.shape);
                described.into_iter().zip(&tags).filter(|(_, carried)| carried.contains(tag)).map(|(face, _)| face.surface.kind).collect()
            };
            if let Some(why) = crate::teardrop::why_not(tag, &holes, &kinds, up, *flat) {
                bail!("node {id} ({label}) {call} cannot point what on names: {why}");
            }
        }
    }
    let drops = crate::teardrop::Teardrops::of(holes.iter().filter(|hole| on.is_empty() || hole.named_by(on)));
    if drops.tools.is_empty() {
        match drops.left.first() {
            Some(at) => bail!(
                "node {id} ({label}) found {} round hole(s) on their side and pointed none: the first, its \
                 roof at ({:.2}, {:.2}, {:.2}), has too little material over it for the point, 0.41 of its \
                 radius. Give .teardropHoles({{ flat: true }}), which ends at the top of the hole, or thicken \
                 the roof",
                drops.left.len(),
                at.x,
                at.y,
                at.z
            ),
            None => bail!(
                "node {id} ({label}) found no round hole to point the roof of: printed up ({}, {}, {}), no \
                 hole lies square to that with its whole roof, 45° each side of its top. Take \
                 .teardropHoles() off, or name the axis that points up on the printer, square to the \
                 holes: .teardropHoles({{ up: \"+y\" }})",
                up.x,
                up.y,
                up.z
            ),
        }
    }
    breadcrumb(&format!("cut the teardrops of node {id} ({label}) over {} hole(s)", drops.tools.len()));
    let before = solid.shape.signed_volume();
    let frame = solid.frame;
    let anchors = solid.anchors.clone();
    // Only under `on`: a plain call keeps the lineage it always had, so a saved check on a tag reads the same.
    let tools: Vec<BuiltShape> = drops.tools.into_iter().map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags })).collect();
    let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
    let (shape, lineage) = unified_tracked(cut.shape, cut.lineage);
    // A teardrop only takes material over its hole, and never more than its point holds.
    let took = before - shape.signed_volume();
    let noise = 1e-6 * before.abs() + 1e-4;
    if took < -noise || took > drops.takes_at_most_mm3 + noise {
        bail!(
            "node {id} ({label}) pointed the roofs of {} hole(s) and took {took:.4} mm³ where the \
             points hold at most {:.4} mm³: the kernel cut something other than the teardrops. \
             Take {call} off and report the part",
            drops.holes - drops.left.len(),
            drops.takes_at_most_mm3
        );
    }
    BuiltShape { shape, lineage, features: cut.features, collisions: cut.collisions, frame, anchors }
    })
}

pub(in crate::backend) fn lower_split_at(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, level: &f64, over: &bool, up: &Option<V3>) -> Result<BuiltShape> {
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
    let seed = if up.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let u = up.cross(seed).normalize();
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
    let (from, to) = if *over { (plane, hi.z + crate::overhang::SPLIT_BEYOND_MM) } else { (lo.z - crate::overhang::SPLIT_BEYOND_MM, plane) };
    let tool = crate::overhang::slab(frame, ((lo.x, lo.y), (hi.x, hi.y)), from, to);
    let met = BooleanShape::common(&solid.shape, &tool);
    if met.shape.faces().count() == 0 {
        bail!("node {id} ({label}) splits at height {level} and nothing lies {} the plane; give a height inside the shape", if *over { "over" } else { "under" });
    }
    let mut lineage = solid.lineage.through_boolean_all(vec![EdgeLineage::primitive(&tool, None)], &met, None, false);
    // A feature's solid is what it was before the split: nothing for a later cut to be measured against.
    lineage.solids_by_source.clear();
    let (shape, lineage) = unified_tracked(met.shape, lineage);
    BuiltShape {
        shape,
        lineage,
        features: solid.features,
        collisions: solid.collisions,
        frame: KernelAnchor::at(offset),
        anchors: KernelAnchors::default(),
    }
    .named(node.tag.as_deref())
    })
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
    }
    .named(node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_fillet(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: &NodeId, radius: &f64, target: &EdgeTarget, recipe: &parcad_core::graph::FilletRecipe) -> Result<BuiltShape> {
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
        FilletContinuity::Tangent => (BlendContinuity::Tangent, "fillets"),
        FilletContinuity::Curvature => (BlendContinuity::Curvature, "smooths"),
    };
    let mut solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, verb, *child, &solid)?;
    let selected = select_edge_target(doc, &solid.shape, target, &solid.lineage, id, label)?;
    let count = selected.report.edges;
    solid.features.add_resolved(selected.report.clone());
    if continuity == BlendContinuity::Curvature {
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

