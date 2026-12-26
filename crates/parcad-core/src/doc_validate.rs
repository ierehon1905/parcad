//! Document-level validation extracted from `graph.rs` (`Bodies`, `printedTogether`,
//! `checks`, and `FrameRef` validation).

use crate::frame_ref::is_valid_anchor_name;
use crate::graph::{Doc, NamedBody, NodeId, Op, Process, V3};

pub(crate) fn validate_doc(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    validate_bodies(doc, live)?;
    crate::group::validate_groups_and_members(doc, live)?;
    validate_extrude_with_holes(doc, live)?;
    validate_checks(doc)?;
    validate_frame_ops(doc, live)?;
    validate_blends(doc, live)?;
    Ok(())
}

fn validate_extrude_with_holes(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    for &id in live {
        if let Op::Extrude { profile, holes, height, draft } = &doc.nodes[id].op {
            if !holes.is_empty() {
                let label = doc.nodes[id].tag.as_deref().unwrap_or("untagged");
                crate::extrude_holes::validate_extrude_holes(profile, holes, *height, *draft)
                    .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            }
        }
    }
    Ok(())
}

/// A blend under zero means nothing, and the kernel built it as a sharp seam that its own cuts did not take for one.
fn validate_blends(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    for &id in live {
        let op = &doc.nodes[id].op;
        if let Op::Union { blend, .. } | Op::Difference { blend, .. } | Op::Intersection { blend, .. } = op {
            if !blend.is_finite() || *blend < 0.0 {
                let label = doc.nodes[id].tag.as_deref().unwrap_or("untagged");
                anyhow::bail!(
                    "node {id} ({label}) blends by {blend} mm: a blend is the radius the seam is rounded to, zero or more. Leave \
                     `blend` out for a sharp seam"
                );
            }
        }
    }
    Ok(())
}

fn validate_frame_ops(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    for &id in live {
        match &doc.nodes[id].op {
            Op::Place { target, anchor, .. } => {
                target
                    .validate()
                    .map_err(|e| anyhow::anyhow!("node {id} (place) target frame: {e}"))?;
                anchor
                    .validate()
                    .map_err(|e| anyhow::anyhow!("node {id} (place) anchor: {e}"))?;
            }
            Op::DefineAnchor { name, frame, .. } => {
                if !is_valid_anchor_name(name) {
                    anyhow::bail!(
                        "node {id} (define_anchor) anchor name {name:?} must start with a letter and use only letters, digits, '-' or '_'"
                    );
                }
                frame
                    .validate()
                    .map_err(|e| anyhow::anyhow!("node {id} (define_anchor) frame: {e}"))?;
            }
            Op::SelectBody { selector, .. } => {
                selector
                    .validate()
                    .map_err(|e| anyhow::anyhow!("node {id} (select_body): {e}"))?;
            }
            _ => {}
        }
    }
    // Check node-id bounds for any symbolic FrameRef carried inside top-level motion checks.
    for (index, check) in doc.checks.iter().enumerate() {
        let mut refs = Vec::new();
        if let Some(frame) = check.turns.as_ref().and_then(|t| t.frame.as_ref()) {
            frame.validate().map_err(|e| anyhow::anyhow!("check {} turns.frame: {e}", index + 1))?;
            frame.referenced_nodes(&mut refs);
        }
        if let Some(frame) = check.slides.as_ref().and_then(|s| s.frame.as_ref()) {
            frame.validate().map_err(|e| anyhow::anyhow!("check {} slides.frame: {e}", index + 1))?;
            frame.referenced_nodes(&mut refs);
        }
        for node_id in refs {
            if node_id >= doc.nodes.len() {
                anyhow::bail!(
                    "check {} references node {node_id}, which does not exist (document has {} nodes)",
                    index + 1,
                    doc.nodes.len()
                );
            }
        }
    }
    Ok(())
}

fn validate_bodies(doc: &Doc, live: &[NodeId]) -> anyhow::Result<()> {
    for &id in live {
        let Op::Bodies { bodies } = &doc.nodes[id].op else {
            continue;
        };
        if id != doc.root {
            anyhow::bail!(
                "node {id} groups several bodies but is not the root: a part's bodies are \
                 the last thing a script returns, as `return {{ base, lid }}`, and cannot \
                 be unioned, cut, moved or filleted as a group — operate on each body \
                 before returning them"
            );
        }
        if bodies.is_empty() {
            anyhow::bail!(
                "the part returns no bodies. Return one shape, or an object naming each \
                 body: `return {{ base, lid }}`"
            );
        }
        if bodies.iter().all(|b| b.reference) {
            anyhow::bail!(
                "every body is a reference; a reference is measured against the part, so at \
                 least one body must be the part itself — leave .reference() off that one"
            );
        }
        for body in bodies {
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
            if body.bought.as_deref().is_some_and(|name| name.trim().is_empty()) {
                anyhow::bail!(
                    "body {:?} is bought with an empty name; name what is bought, as \
                     .bought(\"608 bearing\")",
                    body.name
                );
            }
        }
        validate_printed_together(bodies)?;
        validate_groups(bodies)?;
        let mut seen = std::collections::HashSet::new();
        for body in bodies {
            if body.name.trim().is_empty() {
                anyhow::bail!(
                    "a body has an empty name; every body is looked up by name, so name \
                     each one: `return {{ base, lid }}`"
                );
            }
            if !seen.insert(body.name.as_str()) {
                anyhow::bail!(
                    "two bodies are both named {:?}; give each body its own name",
                    body.name
                );
            }
        }
    }
    Ok(())
}

fn validate_printed_together(bodies: &[NamedBody]) -> anyhow::Result<()> {
    let mut objects: Vec<(&str, Vec<&NamedBody>)> = Vec::new();
    for body in bodies {
        let Some(object) = body.printed_together.as_deref() else {
            continue;
        };
        if object.trim().is_empty() {
            anyhow::bail!(
                "body {:?} prints together in an object with an empty name; name the object: \
                 `return {{ keychain: printedTogether({{ base, logo }}) }}`",
                body.name
            );
        }
        if body.reference || body.made.is_some() || body.bought.is_some() {
            anyhow::bail!(
                "body {:?} prints together in {object:?} but is {}; only printed bodies go in \
                 printedTogether, so return it beside the object",
                body.name,
                if body.reference {
                    "a reference"
                } else if body.made.is_some() {
                    "made another way"
                } else {
                    "bought"
                }
            );
        }
        match objects.iter_mut().find(|(name, _)| *name == object) {
            Some((_, members)) => members.push(body),
            None => objects.push((object, vec![body])),
        }
    }
    for (object, members) in &objects {
        if members.len() < 2 {
            anyhow::bail!(
                "object {object:?} prints only body {:?}; printedTogether is for two or more \
                 bodies printed as one object, so return a lone body by itself",
                members[0].name
            );
        }
        let up = |b: &NamedBody| b.printed_up.unwrap_or(V3 { x: 0.0, y: 0.0, z: 1.0 });
        if let Some(other) = members.iter().find(|b| {
            let (a, b) = (up(members[0]), up(b));
            (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs() > 1e-9
        }) {
            anyhow::bail!(
                "bodies {:?} and {:?} print together in {object:?} but face different ways up; \
                 an object is laid on the bed whole, so give every body in it the same \
                 .printedUp(), or none",
                members[0].name,
                other.name
            );
        }
        if bodies
            .iter()
            .any(|b| b.name == *object && b.printed_together.as_deref() != Some(*object))
        {
            anyhow::bail!(
                "object {object:?} has the name of a body outside it; name the object something \
                 no body is called"
            );
        }
    }
    Ok(())
}

/// A check says one name and means one thing, so no name is a body's and a
/// group's, or that of two groups in different places.
fn validate_groups(bodies: &[NamedBody]) -> anyhow::Result<()> {
    let mut places: Vec<&[String]> = Vec::new();
    for body in bodies {
        let elsewhere = |b: &&NamedBody| b.printed_together.is_some() && b.printed_together == body.printed_together && b.group != body.group;
        if let Some(other) = bodies.iter().find(elsewhere) {
            let object = body.printed_together.as_deref().unwrap_or_default();
            anyhow::bail!("bodies {:?} and {:?} print together in {object:?} from two different groups; give each printedTogether its own name", body.name, other.name);
        }
        for depth in 1..=body.group.len() {
            let place = &body.group[..depth];
            let name = &place[depth - 1];
            if name.trim().is_empty() {
                anyhow::bail!("body {:?} is in a group with an empty name; name each group: `return {{ display: {{ ring, glass }} }}`", body.name);
            }
            if bodies.iter().any(|b| b.name == *name) {
                anyhow::bail!("{name:?} names a body and a group of them; a check could mean either, so rename one");
            }
            if bodies.iter().any(|b| b.printed_together.as_ref() == Some(name)) {
                anyhow::bail!("{name:?} names a printedTogether and a group; rename one");
            }
            if places.iter().any(|other| other.last() == Some(name) && *other != place) {
                anyhow::bail!("two groups are both named {name:?}; give each group its own name");
            }
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    Ok(())
}

fn validate_checks(doc: &Doc) -> anyhow::Result<()> {
    if doc.checks.is_empty() && doc.mechanism.is_none() && doc.movements.is_empty() {
        return Ok(());
    }
    let names = doc.names();
    if doc.mechanism.is_some() && !doc.movements.is_empty() {
        anyhow::bail!("the graph has a mechanism and movements; a part has one mechanism on one drive, or names every movement");
    }
    crate::mechanism::validate_movements(&doc.movements).map_err(|e| anyhow::anyhow!("{e}"))?;
    for mechanism in doc.mechanism.iter().chain(&doc.movements) {
        mechanism.validate(&names.bodies).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let linkages = doc.linkages().map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut tags: Vec<&str> = doc.tags().into_iter().map(|(_, tag)| tag).collect();
    tags.dedup();
    for (index, check) in doc.checks.iter().enumerate() {
        check
            .validate(index + 1, &names, &tags, &linkages)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if check.moves.is_some() {
            if linkages.iter().all(|linkage| check.moving_pairs(linkage, &names, &doc.checks).is_empty()) {
                anyhow::bail!(
                    "check {} ({}) reads no pair: every pair the mechanism moves is named by a pushes check, so drop \
                     this check or name the bodies it is about",
                    index + 1,
                    check.sentence()
                );
            }
        }
    }
    Ok(())
}
