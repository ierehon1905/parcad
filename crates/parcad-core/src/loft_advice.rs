//! What to build in place of a smooth loft refused for bulging, worked out from its own
//! sections. What each wording did: docs/WRITING_FOR_MODELS.md, "a refusal is obeyed".

use crate::graph::LoftSection;
use crate::section::{Section, Segment};

/// A section's box in plan, at its height.
struct Level {
    z: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    /// For a rectangle, the corner of its box each corner sits at: walls pair corners by index.
    corners: Option<[usize; 4]>,
    /// Per axis: straight across at both ends of the box along it.
    flat_ends: [bool; 2],
}

impl Level {
    fn width(&self, axis: usize) -> f64 {
        self.hi[axis] - self.lo[axis]
    }
}

/// The fix for a smooth loft that bulges out of its sections, with the call written out.
pub fn bulging_loft_fix(sections: &[LoftSection], resolved: &[Option<Section>]) -> String {
    let strips = "Ruled walls, without `smooth`, cannot bulge, but make every round out of flat strips";
    let levels = levels(sections, resolved);
    let constant = constant_axis(&levels);
    let along = constant.or_else(|| lying_axis(&levels));
    let Some((along, call)) = along.and_then(|axis| Some((axis, extruded_slice(&levels, axis)?))) else {
        return format!("Add an intermediate section where it bulges. {strips}");
    };
    let (from, to) = span(&levels, along);
    let length = hundredths(to - from);
    if constant.is_some() {
        let axis = ["x", "y"][along];
        let (from, to) = (hundredths(from), hundredths(to));
        return format!(
            "Every section is a rectangle over the same {axis} {from} to {to}, so this part is one slice, {length} mm long, and needs no loft: draw that slice once, width by height, and extrude it. From these sections, with a round top: `{call}`. {strips}"
        );
    }
    format!(
        "If the part is one slice that stays the same along its {length} mm length, between two flat ends, it needs no loft: draw that slice once, width by height, and extrude it. From these sections, with a round top: `{call}`. If its outline changes in every direction, add an intermediate section where it bulges. {strips}"
    )
}

fn levels(sections: &[LoftSection], resolved: &[Option<Section>]) -> Vec<Level> {
    let level = |(section, outline): (&LoftSection, &Option<Section>)| {
        let (lo, hi) = match (outline, section.point) {
            (Some(outline), _) => outline.bounds(),
            (None, Some(p)) => (p, p),
            (None, None) => return None,
        };
        let corners = outline.as_ref().and_then(|o| rectangle_corners(o, lo, hi));
        let flat_ends = [0, 1].map(|axis| outline.as_ref().is_none_or(|o| has_flat_ends(o, lo, hi, axis)));
        Some(Level { z: section.z, lo, hi, corners, flat_ends })
    };
    sections.iter().zip(resolved).filter_map(level).collect()
}

/// Which corner of its box each of the outline's four corners is, when it is a rectangle.
fn rectangle_corners(outline: &Section, lo: [f64; 2], hi: [f64; 2]) -> Option<[usize; 4]> {
    let polygon = outline.polygon.as_deref().filter(|_| outline.inset.is_none())?;
    let drawn: [[f64; 2]; 4] = polygon.try_into().ok()?;
    let of_box = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let found = drawn.map(|p| of_box.iter().position(|c| same(p[0], c[0]) && same(p[1], c[1])));
    let corners = [found[0]?, found[1]?, found[2]?, found[3]?];
    (0..4).all(|corner| corners.contains(&corner)).then_some(corners)
}

/// Straight edges cover at least half of the outline's width at each end of the axis.
fn has_flat_ends(outline: &Section, lo: [f64; 2], hi: [f64; 2], axis: usize) -> bool {
    let across = 1 - axis;
    // An inset section's segments are the outline it is stepped in from.
    outline.inset.is_none() && [lo[axis], hi[axis]].into_iter().all(|end| {
        let flat: f64 = outline.segments.iter().map(|segment| match segment {
            Segment::Line { a, b } if same(a[axis], end) && same(b[axis], end) => (a[across] - b[across]).abs(),
            _ => 0.0,
        }).sum();
        flat >= (hi[across] - lo[across]) / 2.0
    })
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The axis every section spans alike, when all are rectangles drawn from one corner: the part is one slice along it.
fn constant_axis(levels: &[Level]) -> Option<usize> {
    let first = levels.first()?;
    if first.corners.is_none() || levels.iter().any(|l| l.corners != first.corners) {
        return None;
    }
    [0, 1].into_iter().find(|&axis| levels.iter().all(|l| same(l.lo[axis], first.lo[axis]) && same(l.hi[axis], first.hi[axis])))
}

fn span(levels: &[Level], axis: usize) -> (f64, f64) {
    levels.iter().fold((f64::MAX, f64::MIN), |(lo, hi), l| (lo.min(l.lo[axis]), hi.max(l.hi[axis])))
}

/// The longer side in plan, when the part lies along it between flat ends. A hull or a vase
/// built up Z along its own length is the loft it should be, and gets no such advice.
fn lying_axis(levels: &[Level]) -> Option<usize> {
    let length = |axis| {
        let (lo, hi) = span(levels, axis);
        hi - lo
    };
    let axis = if length(0) > length(1) { 0 } else { 1 };
    let height = levels.last()?.z - levels.first()?.z;
    (length(axis) >= height && levels.iter().all(|l| l.flat_ends[axis])).then_some(axis)
}

/// The sections seen from the end: the bottom one, the widest below the top, and an arc over them.
fn extruded_slice(levels: &[Level], along: usize) -> Option<String> {
    let across = 1 - along;
    let (top, below) = levels.split_last()?;
    let bottom = below.first().filter(|l| l.width(across) > 0.005)?;
    let widest = below.iter().max_by(|a, b| a.width(across).total_cmp(&b.width(across)).then(a.z.total_cmp(&b.z)))?;
    if top.width(across) > widest.width(across) + 1e-6 {
        return None;
    }
    let (left, right) = (widest.lo[across], widest.hi[across]);
    let half = (right - left) / 2.0;
    // Taller than a half circle, the arc would reach out past the sides.
    let half_circle = top.z - half;
    let shoulder = if widest.z > bottom.z { widest.z.max(half_circle) } else { half_circle.max(top.z - (top.z - bottom.z) / 3.0) };

    if hundredths(top.z) <= hundredths(shoulder) {
        return None;
    }

    let mut corners = vec![(bottom.lo[across], bottom.hi[across], bottom.z), (left, right, widest.z), (left, right, shoulder)];
    corners.dedup_by(|a, b| same(a.0, b.0) && same(a.1, b.1) && same(a.2, b.2));
    let point = |x: f64, z: f64| format!("[{}, {}]", hundredths(x), hundredths(z));
    let up = corners.iter().map(|&(_, right, z)| point(right, z));
    let down = corners.iter().rev().map(|&(left, _, z)| point(left, z));
    let arc = format!("{{ through: {} }}", point((left + right) / 2.0, top.z));
    let slice = up.chain([arc]).chain(down).collect::<Vec<_>>().join(", ");

    let (from, to) = span(levels, along);
    let laid_along = [r#".rotate("x", 90).rotate("z", 90)"#, r#".rotate("x", 90)"#][along];
    let middle = hundredths((from + to) / 2.0);
    let moved = match (middle == 0.0, along) {
        (true, _) => String::new(),
        (false, 0) => format!(".at({middle}, 0, 0)"),
        (false, _) => format!(".at(0, {middle}, 0)"),
    };
    Some(format!("extrude([{slice}], {}){laid_along}{moved}", hundredths(to - from)))
}

/// Two decimals, and never `-0`.
fn hundredths(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0 + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Op;

    fn fix(sections: serde_json::Value) -> String {
        let sections: Vec<LoftSection> = serde_json::from_value(sections).unwrap();
        let resolved = Op::validate_loft(&sections, true).unwrap();
        bulging_loft_fix(&sections, &resolved)
    }

    fn plan(x: [f64; 2], y: [f64; 2], z: f64) -> serde_json::Value {
        serde_json::json!({ "z": z, "outline": [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]] })
    }

    #[test]
    fn rectangles_over_one_length_are_said_to_be_one_slice() {
        let x = [-50.0, 50.0];
        let chest = fix(serde_json::json!([plan(x, [-25.0, 25.0], 0.0), plan(x, [-27.0, 27.0], 48.0), plan(x, [-25.0, 25.0], 56.0)]));
        assert!(chest.starts_with("Every section is a rectangle over the same x -50 to 50, so this part is one slice, 100 mm long"), "{chest}");
        let call = r#"`extrude([[25, 0], [27, 48], { through: [0, 56] }, [-27, 48], [-25, 0]], 100).rotate("x", 90).rotate("z", 90)`"#;
        assert!(chest.contains(call), "{chest}");
        assert!(!chest.contains("intermediate section"), "{chest}");
    }

    #[test]
    fn the_constant_side_is_the_length_even_when_it_is_the_short_one() {
        let y = [0.0, 30.0];
        let arch = fix(serde_json::json!([plan([-50.0, 50.0], y, 0.0), plan([-60.0, 60.0], y, 10.0), plan([-20.0, 20.0], y, 40.0)]));
        assert!(arch.starts_with("Every section is a rectangle over the same y 0 to 30, so this part is one slice, 30 mm long"), "{arch}");
        assert!(arch.contains(r#"[-50, 0]], 30).rotate("x", 90).at(0, 15, 0)`"#), "{arch}");
    }

    #[test]
    fn a_length_that_changes_is_only_supposed() {
        let loaf = fix(serde_json::json!([plan([-45.0, 45.0], [-20.0, 20.0], 0.0), plan([-46.0, 46.0], [-21.0, 21.0], 28.0), plan([-35.0, 35.0], [-15.0, 15.0], 42.0)]));
        assert!(loaf.starts_with("If the part is one slice that stays the same along its 92 mm length"), "{loaf}");
        assert!(loaf.contains("[21, 28], { through: [0, 42] }, [-21, 28]"), "{loaf}");
        assert!(loaf.contains("add an intermediate section where it bulges"), "{loaf}");
    }

    #[test]
    fn a_rounded_corner_is_no_longer_one_slice() {
        let rounded = |width: f64, z: f64| {
            let corner = |x: f64, y: f64| serde_json::json!({ "at": [x, y], "round": 3 });
            serde_json::json!({ "z": z, "outline": [corner(-50.0, -width), corner(50.0, -width), corner(50.0, width), corner(-50.0, width)] })
        };
        let soft = fix(serde_json::json!([rounded(25.0, 0.0), rounded(28.0, 28.0), rounded(20.0, 56.0)]));
        assert!(soft.starts_with("If the part is one slice that stays the same along its 100 mm length"), "{soft}");
    }

    #[test]
    fn the_arc_never_reaches_past_the_sides() {
        let x = [-40.0, 40.0];
        let tall = fix(serde_json::json!([plan(x, [-10.0, 10.0], 0.0), plan(x, [-12.0, 12.0], 20.0), plan(x, [-5.0, 5.0], 60.0)]));
        assert!(tall.contains("[12, 20], [12, 48], { through: [0, 60] }, [-12, 48], [-12, 20]"), "{tall}");
    }

    #[test]
    fn a_hull_built_up_its_own_length_keeps_its_loft() {
        let hull = fix(serde_json::json!([plan([-22.0, 22.0], [-14.0, 14.0], 0.0), plan([-20.0, 20.0], [-13.0, 14.0], 65.0), plan([-1.0, 1.0], [-10.0, 14.0], 130.0)]));
        assert!(hull.starts_with("Add an intermediate section where it bulges."), "{hull}");
        assert!(!hull.contains("extrude"), "{hull}");
    }

    #[test]
    fn a_plan_with_a_pointed_end_keeps_its_loft() {
        let pointed = |width: f64, z: f64| serde_json::json!({ "z": z, "outline": [[-60, -width], [30, -width], [65, 0], [30, width], [-60, width]] });
        let hull = fix(serde_json::json!([pointed(12.0, 0.0), pointed(24.0, 14.0), pointed(20.0, 28.0)]));
        assert!(!hull.contains("extrude"), "{hull}");
    }

    #[test]
    fn a_top_wider_than_all_below_it_gets_no_round_top() {
        let x = [-40.0, 40.0];
        let tray = fix(serde_json::json!([plan(x, [-10.0, 10.0], 0.0), plan(x, [-6.0, 6.0], 20.0), plan(x, [-30.0, 30.0], 34.0)]));
        assert!(!tray.contains("extrude"), "{tray}");
    }

    #[test]
    fn a_rectangle_started_at_another_corner_is_not_one_slice() {
        let turned = serde_json::json!({ "z": 28, "outline": [[45, -21], [45, 21], [-45, 21], [-45, -21]] });
        let x = [-45.0, 45.0];
        let twisted = fix(serde_json::json!([plan(x, [-20.0, 20.0], 0.0), turned, plan(x, [-8.0, 8.0], 42.0)]));
        assert!(!twisted.contains("Every section is a rectangle"), "{twisted}");
    }

    #[test]
    fn an_arc_with_no_rise_is_not_printed() {
        let x = [-40.0, 40.0];
        let flat = fix(serde_json::json!([plan(x, [-20.0, 20.0], 0.0), plan(x, [-22.0, 22.0], 41.999), plan(x, [-10.0, 10.0], 42.0)]));
        assert!(!flat.contains("extrude"), "{flat}");
    }

    #[test]
    fn an_inset_section_gets_no_size_that_is_its_outlines() {
        let inset = |width: f64, z: f64| {
            let outline = [[-50.0, -width], [50.0, -width], [50.0, width], [-50.0, width]];
            serde_json::json!({ "z": z, "outline": [{ "inset": outline, "by": 2 }] })
        };
        let stepped = fix(serde_json::json!([inset(25.0, 0.0), inset(28.0, 28.0), inset(20.0, 56.0)]));
        assert!(!stepped.contains("extrude"), "{stepped}");
    }

    #[test]
    fn a_top_that_closes_to_a_point_still_lies() {
        let loaf = fix(serde_json::json!([plan([-45.0, 45.0], [-20.0, 20.0], 0.0), plan([-46.0, 46.0], [-21.0, 21.0], 28.0), { "z": 42, "point": [0, 0] }]));
        assert!(loaf.starts_with("If the part is one slice"), "{loaf}");
    }
}
