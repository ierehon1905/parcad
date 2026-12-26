//! Validation helpers for 2D extruded regions with holes (`Op::Extrude.holes`).

use crate::graph::Op;
use crate::section::{Section, SectionEntry};

/// Validate an `Op::Extrude` outer profile together with optional inner hole
/// profiles.
///
/// Exact geometric containment (each hole strictly inside the outer profile)
/// and pairwise hole disjointness are enforced in `parcad-occt` on the exact
/// OCCT B-rep wires/faces so that curves, arcs, `{ fit }`, and `inset()` holes
/// are checked with zero polygon approximation.
pub fn validate_extrude_holes(
    profile: &[SectionEntry],
    holes: &[Vec<SectionEntry>],
    height: f64,
    draft: f64,
) -> anyhow::Result<(Section, f64, Option<Vec<[f64; 2]>>, Vec<Section>)> {
    if !holes.is_empty() && (!draft.is_finite() || draft.abs() > 1e-12) {
        anyhow::bail!(
            "extrude with holes does not support draft (got draft {draft}°); \
             extrude without draft and cut tapered pockets separately, or omit draft"
        );
    }
    let (outer, inset, top) = Op::draft_inset(profile, height, draft)?;
    let mut resolved_holes = Vec::with_capacity(holes.len());
    for (index, hole) in holes.iter().enumerate() {
        let resolved = Op::validate_outline(hole)
            .map_err(|e| anyhow::anyhow!("hole {}: {e}", index + 1))?;
        resolved_holes.push(resolved);
    }
    Ok((outer, inset, top, resolved_holes))
}
