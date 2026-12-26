//! Print tricks already in a script, named under any verdict.
//!
//! docs/PERCEPTION.md §29.

use super::*;

/// The call a print trick is written as, and what it does to the shape.
fn trick_of(op: &Op) -> Option<(String, String)> {
    let (deed, on) = match op {
        Op::TeardropHoles { flat: true, on, .. } if on.is_empty() => ("ending the roof of each round hole lying on its side on two 45° sides and a flat", on),
        Op::TeardropHoles { flat: true, on, .. } => ("ending on two 45° sides and a flat the roof of each round hole lying on its side{on}", on),
        Op::TeardropHoles { on, .. } => ("pointing the roof of each round hole lying on its side{on}", on),
        Op::BridgeHoles { on, .. } => ("stepping the roof over each hole in a ceiling{on}", on),
        _ => return None,
    };
    let quoted: Vec<String> = on.iter().map(|tag| js_string(tag)).collect();
    let named = if quoted.is_empty() { String::new() } else { format!(" that {} names", quoted.join(" or ")) };
    Some((op.print_trick_call()?, deed.replace("{on}", &named)))
}

/// Every print trick of `doc` that left faces on the built part, by body and
/// call. A face is a trick's when the trick is its first maker
/// (`FaceSummary::made_by`): it was cut by the op, not carried from the drawing.
pub fn tricks(doc: &Doc, faces: &[FaceSummary]) -> Vec<PrintFinding> {
    let mut made: std::collections::BTreeMap<(Option<&str>, String), (String, Vec<u32>, f64)> = std::collections::BTreeMap::new();
    // A reference is a body drawn for a fit, and a bought or cut one is not printed: no trick of theirs is the print's.
    let unprinted: Vec<&str> = doc.bodies().unwrap_or_default().iter().filter(|b| !b.printed()).map(|b| b.name.as_str()).collect();
    for (number, face) in faces.iter().enumerate().filter(|(_, face)| !face.body.as_deref().is_some_and(|b| unprinted.contains(&b))) {
        let makers = face.made_by.iter().filter_map(|chain| doc.nodes.get(*chain.first()? as usize)).filter_map(|node| trick_of(&node.op));
        // A face two tricks made is each one's, once.
        let mut seen: Vec<String> = Vec::new();
        for (call, deed) in makers {
            if seen.contains(&call) {
                continue;
            }
            seen.push(call.clone());
            let entry = made.entry((face.body.as_deref(), call)).or_insert((deed, Vec::new(), 0.0));
            entry.1.push(number as u32);
            entry.2 += face.area_mm2;
        }
    }
    made.into_iter()
        .map(|((body, call), (deed, faces, area))| PrintFinding {
            kind: "trick",
            what: format!(
                "{} carries a print trick: {call} made {} face{}, {} mm² of surface, that the part as drawn does not have, {deed}",
                body.map_or_else(|| "the part".to_string(), |b| format!("body `{b}`")),
                faces.len(),
                if faces.len() == 1 { "" } else { "s" },
                round_tenth(area),
            ),
            fix: "a print trick changes the shape to suit the printer and is the user's choice, like a turn, a split or a \
                  redraw. If you added it, the part is not fixed yet: tell the user what it changed and what each other \
                  way leaves facing down, measured, and keep it on their yes"
                .to_string(),
            body: body.map(str::to_string),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces,
        })
        .collect()
}
