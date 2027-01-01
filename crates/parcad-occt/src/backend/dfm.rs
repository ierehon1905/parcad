//! Manufacturing-process / DFM passes separated from core B-rep primitives,
//! booleans, and edge treatments.
//!
//! Architectural boundary (Core v2 Phase 4B):
//! `Op::BridgeHoles` (counterbore bridging steps) and `Op::TeardropHoles`
//! (self-supporting 45° roofs on horizontal bores) live here rather than beside
//! core B-rep operations in `backend/ops/`. New manufacturing-process helpers
//! belong in this module or compose over face/hole selectors + standard
//! booleans instead of adding new core B-rep `Op` variants.

use crate::backend::*;

pub(in crate::backend) fn lower_bridge_holes(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: &NodeId,
    layer: &f64,
    up: &Option<V3>,
    on: &[String],
) -> Result<BuiltShape> {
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
    let tools: Vec<BuiltShape> = steps
        .tools
        .into_iter()
        .map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags }))
        .collect();
    let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
    let (shape, lineage) = unified_tracked(cut.shape, cut.lineage, &cut.inputs);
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
    Ok(BuiltShape {
        shape,
        lineage,
        features: cut.features,
        collisions: cut.collisions,
        frame,
        anchors,
        group: None,
    })
}

pub(in crate::backend) fn lower_teardrop_holes(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: &NodeId,
    flat: &bool,
    up: &Option<V3>,
    on: &[String],
) -> Result<BuiltShape> {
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
                described
                    .into_iter()
                    .zip(&tags)
                    .filter(|(_, carried)| carried.contains(tag))
                    .map(|(face, _)| face.surface.kind)
                    .collect()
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
    let tools: Vec<BuiltShape> = drops
        .tools
        .into_iter()
        .map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags }))
        .collect();
    let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
    let (shape, lineage) = unified_tracked(cut.shape, cut.lineage, &cut.inputs);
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
    Ok(BuiltShape {
        shape,
        lineage,
        features: cut.features,
        collisions: cut.collisions,
        frame,
        anchors,
        group: None,
    })
}
