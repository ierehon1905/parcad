//! Validation and lookup helpers for composable multi-body groups
//! (`Op::Group` and `Op::GroupMember`).

use std::collections::HashSet;

use crate::frame_ref::{FrameRef, OverTarget, PlacementAnchor};
use crate::graph::{Doc, NamedBody, NodeId, Op, Process};
use crate::selectors::{DirectionRef, SelectorFrameRef};

/// Whether `id` evaluates to a composable multi-body group (`Op::Group` or a
/// rigid transform / `Op::DefineAnchor` wrapping one).
pub fn is_group_node(doc: &Doc, id: NodeId) -> bool {
    underlying_group(doc, id).is_some()
}

/// Walk down through rigid transforms and `Op::DefineAnchor` to the underlying
/// `Op::Group`'s member slice, or `None` if `id` is a single solid/surface.
pub fn underlying_group(doc: &Doc, mut id: NodeId) -> Option<&[NamedBody]> {
    let mut visited = 0usize;
    let limit = doc.nodes.len();
    loop {
        if visited > limit {
            return None;
        }
        visited += 1;
        match &doc.nodes.get(id)?.op {
            Op::Group { bodies } => return Some(bodies),
            Op::Translate { child, .. }
            | Op::Rotate { child, .. }
            | Op::Mirror { child, .. }
            | Op::Scale { child, .. }
            | Op::Place { child, .. }
            | Op::DefineAnchor { child, .. } => id = *child,
            _ => return None,
        }
    }
}

/// Names of the bodies inside a group-valued node.
pub fn group_body_names(doc: &Doc, id: NodeId) -> Vec<String> {
    underlying_group(doc, id)
        .map(|bodies| bodies.iter().map(|b| b.name.clone()).collect())
        .unwrap_or_default()
}

/// Resolve the underlying child `NodeId` of member `name` inside `group_id`
/// (used by [`Doc::body_materials`] to walk a member's own material chain).
pub fn find_group_member_child(doc: &Doc, group_id: NodeId, name: &str) -> Option<NodeId> {
    underlying_group(doc, group_id)?
        .iter()
        .find(|body| body.name == name)
        .map(|body| body.child)
}

fn refuse_group_operand(doc: &Doc, id: NodeId, verb: &str, group_id: NodeId) -> anyhow::Error {
    let label = doc.nodes[id].tag.as_deref().unwrap_or("untagged");
    let names = group_body_names(doc, group_id);
    let list = names.join(", ");
    let first = names.first().map(String::as_str).unwrap_or("body");
    anyhow::anyhow!(
        "node {id} ({label}) cannot {verb} a multi-body group ({list}); \
         pick a single body with .body({first:?}) or transform the group instead"
    )
}

fn validate_member_marks(body: &NamedBody) -> anyhow::Result<()> {
    if let Some(up) = body.printed_up {
        let length = (up.x * up.x + up.y * up.y + up.z * up.z).sqrt();
        if !length.is_finite() || (length - 1.0).abs() > 1e-6 {
            anyhow::bail!(
                "body {:?} prints up ({}, {}, {}), which is not a unit direction; \
                 .printedUp() takes an axis name or a direction it normalises",
                body.name,
                up.x,
                up.y,
                up.z
            );
        }
        if body.reference {
            anyhow::bail!(
                "body {:?} is a reference with a print orientation; a reference is \
                 never printed, so leave .printedUp() off it",
                body.name
            );
        }
        if body.made.is_some() || body.bought.is_some() {
            anyhow::bail!(
                "body {:?} has a print orientation but is {}; it is not printed, so \
                 leave .printedUp() off it",
                body.name,
                if body.made.is_some() {
                    "made another way (.made())"
                } else {
                    "bought (.bought())"
                }
            );
        }
    }
    let marks = [body.reference, body.made.is_some(), body.bought.is_some()];
    if marks.iter().filter(|&&m| m).count() > 1 {
        anyhow::bail!(
            "body {:?} is marked more than one of .reference(), .made() and \
             .bought(); a body is either a reference, made, or bought, so keep the \
             one it is",
            body.name
        );
    }
    if let Some(Process::Sheet { thickness_mm, .. }) = &body.made {
        if !(thickness_mm.is_finite() && *thickness_mm > 0.0) {
            anyhow::bail!(
                "body {:?} is cut from a sheet {thickness_mm} mm thick; a sheet's \
                 thickness is a positive number of millimetres, as sheet(18)",
                body.name
            );
        }
    }
    if body
        .bought
        .as_deref()
        .is_some_and(|name| name.trim().is_empty())
    {
        anyhow::bail!(
            "body {:?} is bought with an empty name; name what is bought, as \
             .bought(\"608 bearing\")",
            body.name
        );
    }
    Ok(())
}

fn check_dir_no_group_face(doc: &Doc, id: NodeId, dir: &DirectionRef) -> anyhow::Result<()> {
    if let DirectionRef::FrameAxis { frame, .. } = dir {
        if let SelectorFrameRef::Ref(fref) = frame.as_ref() {
            check_frame_ref_no_group_face(doc, id, fref)?;
        }
    }
    Ok(())
}

fn check_frame_ref_no_group_face(doc: &Doc, id: NodeId, fref: &FrameRef) -> anyhow::Result<()> {
    match fref {
        FrameRef::OfFace { shape, .. } => {
            if is_group_node(doc, *shape) {
                return Err(refuse_group_operand(doc, id, "select faces on", *shape));
            }
        }
        FrameRef::Transform { base, over, facing, aim, .. } => {
            check_frame_ref_no_group_face(doc, id, base)?;
            if let Some(OverTarget::Frame(other)) = over {
                check_frame_ref_no_group_face(doc, id, other)?;
            }
            if let Some(dir) = facing {
                check_dir_no_group_face(doc, id, dir)?;
            }
            if let Some(a) = aim {
                if let OverTarget::Frame(other) = &a.target {
                    check_frame_ref_no_group_face(doc, id, other)?;
                }
                if let Some(up) = &a.up {
                    check_dir_no_group_face(doc, id, up)?;
                }
            }
        }
        FrameRef::World { .. } | FrameRef::Anchor { .. } | FrameRef::ShapeFrame { .. } => {}
    }
    Ok(())
}

/// Validate all `Op::Group`, `Op::GroupMember`, and group-vs-solid boundaries
/// across `live` nodes.
pub(crate) fn validate_groups_and_members(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    for &id in live {
        match &doc.nodes[id].op {
            Op::Group { bodies } => {
                if bodies.is_empty() {
                    anyhow::bail!(
                        "node {id} (group) has no bodies; pass at least one named shape: group({{ pcb, usb }})"
                    );
                }
                let mut seen = HashSet::new();
                for body in bodies {
                    if body.name.trim().is_empty() {
                        anyhow::bail!(
                            "node {id} (group) has a body with an empty name; give each body in a group a name"
                        );
                    }
                    if !seen.insert(body.name.as_str()) {
                        anyhow::bail!(
                            "node {id} (group) has two bodies named {:?}; give each body in a group its own name",
                            body.name
                        );
                    }
                    if is_group_node(doc, body.child) {
                        return Err(refuse_group_operand(
                            doc,
                            id,
                            "directly nest without member extraction",
                            body.child,
                        ));
                    }
                    validate_member_marks(body)?;
                }
            }
            Op::GroupMember { group, name } => {
                let Some(bodies) = underlying_group(doc, *group) else {
                    anyhow::bail!(
                        "node {id} (group_member) asks for body {name:?} of node {group}, which is not a group"
                    );
                };
                if !bodies.iter().any(|b| b.name == *name) {
                    let known: Vec<&str> = bodies.iter().map(|b| b.name.as_str()).collect();
                    anyhow::bail!(
                        "node {id} (group_member) asks for body {name:?}, which is not in the group; its bodies are {}",
                        known.join(", ")
                    );
                }
            }
            Op::Bodies { bodies } => {
                for body in bodies {
                    if is_group_node(doc, body.child) {
                        return Err(refuse_group_operand(
                            doc,
                            id,
                            "assign directly as a single body",
                            body.child,
                        ));
                    }
                }
            }
            Op::Union { children, .. } => {
                for &c in children {
                    if is_group_node(doc, c) {
                        return Err(refuse_group_operand(doc, id, "union", c));
                    }
                }
            }
            Op::Intersection { children, .. } => {
                for &c in children {
                    if is_group_node(doc, c) {
                        return Err(refuse_group_operand(doc, id, "intersect", c));
                    }
                }
            }
            Op::Difference { base, tools, .. } => {
                if is_group_node(doc, *base) {
                    return Err(refuse_group_operand(doc, id, "cut", *base));
                }
                for &t in tools {
                    if is_group_node(doc, t) {
                        return Err(refuse_group_operand(doc, id, "cut with", t));
                    }
                }
            }
            Op::Fillet { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "fillet", *child));
                }
            }
            Op::Chamfer { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "chamfer", *child));
                }
            }
            Op::Shell { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "shell", *child));
                }
            }
            Op::Offset { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "offset", *child));
                }
            }
            Op::BridgeHoles { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "bridge holes on", *child));
                }
            }
            Op::TeardropHoles { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "teardrop holes on", *child));
                }
            }
            Op::SplitAt { child, .. }
            | Op::Pin { child, .. }
            | Op::StepIn { child, .. }
            | Op::PocketFor { child, .. }
            | Op::Piece { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "split or joint", *child));
                }
            }
            Op::SelectBody { child, selector } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "select a piece of", *child));
                }
                if let Some(dir) = &selector.at {
                    check_dir_no_group_face(doc, id, dir)?;
                }
                if let Some(SelectorFrameRef::Ref(fref)) = &selector.in_frame {
                    check_frame_ref_no_group_face(doc, id, fref)?;
                }
            }
            Op::Mark { child, mark, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "mark", *child));
                }
                if is_group_node(doc, *mark) {
                    return Err(refuse_group_operand(doc, id, "mark with", *mark));
                }
            }
            Op::Patch { child, .. }
            | Op::Thicken { child, .. }
            | Op::OffsetSurface { child, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "surface-operate on", *child));
                }
            }
            Op::Stitch { children, .. } => {
                for &c in children {
                    if is_group_node(doc, c) {
                        return Err(refuse_group_operand(doc, id, "stitch", c));
                    }
                }
            }
            Op::Trim { child, tool, .. } => {
                if is_group_node(doc, *child) {
                    return Err(refuse_group_operand(doc, id, "trim", *child));
                }
                if let Some(t) = tool {
                    if is_group_node(doc, *t) {
                        return Err(refuse_group_operand(doc, id, "trim with", *t));
                    }
                }
            }
            Op::Place { target, anchor, .. } => {
                check_frame_ref_no_group_face(doc, id, target)?;
                if let PlacementAnchor::MateFrame { frame, .. } = anchor {
                    check_frame_ref_no_group_face(doc, id, frame)?;
                }
            }
            Op::DefineAnchor { frame, .. } => {
                check_frame_ref_no_group_face(doc, id, frame)?;
            }
            _ => {}
        }
    }
    Ok(())
}
