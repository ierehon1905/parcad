//! An outline stepped inward or outward: `{ inset }` and `{ outset }`, and
//! how far the stepped outline can reach before the kernel has built it.

use super::{dist, polygon_is_convex, polygon_self_intersection, resolve_checking, Section, SectionEntry, Segment, P2};

impl Segment {
    /// The unit directions this piece leaves its start and arrives at its end
    /// in; a fit's are its first and last chords'.
    pub(super) fn directions(&self) -> (P2, P2) {
        let unit = |from: &P2, to: &P2| {
            let length = dist(from, to);
            [(to[0] - from[0]) / length, (to[1] - from[1]) / length]
        };
        let first = |points: &[P2]| {
            let next = points.iter().find(|p| dist(p, &points[0]) > 1e-9).unwrap_or(&points[0]);
            unit(&points[0], next)
        };
        let last = |points: &[P2]| {
            let end = &points[points.len() - 1];
            let before = points.iter().rev().find(|p| dist(p, end) > 1e-9).unwrap_or(end);
            unit(before, end)
        };
        match self {
            Self::Line { a, b } => (unit(a, b), unit(a, b)),
            Self::Arc { a, b, centre, sweep, .. } => {
                let along = |p: &P2| {
                    let out = unit(centre, p);
                    [-out[1] * sweep.signum(), out[0] * sweep.signum()]
                };
                (along(a), along(b))
            }
            Self::Curve(c) => (first(&c.poles), last(&c.poles)),
            // A closed fit is one smooth loop, so its joint has no turn.
            Self::Fit { points, closed: true, .. } => (first(points), first(points)),
            Self::Fit { points, closed: false, .. } => (first(points), last(points)),
        }
    }
}

impl Section {
    /// How far the kernel steps the outline outward, when it does.
    pub fn outset(&self) -> Option<f64> {
        self.inset.filter(|by| *by < 0.0).map(f64::abs)
    }

    /// Refuse a turned outline whose outward step lands left of the axis;
    /// `further` says where to draw it instead.
    pub(crate) fn outset_clears_the_axis(&self, op: &str, drawn: &str, further: &str) -> anyhow::Result<()> {
        let leftmost = self.leftmost();
        match self.outset() {
            Some(by) if leftmost < -1e-9 => anyhow::bail!(
                "{op} {drawn}'s outline stepped outward by {by} reaches radius {leftmost:.4}, left of the axis. A {drawn} that crosses the axis sweeps through itself; draw the outline {further}"
            ),
            _ => Ok(()),
        }
    }

    /// Each corner of the outline with where it lands stepped outward by `by`:
    /// one that points outward `by / cos(turn / 2)` along its bisector, where
    /// the two offsets meet, and a smooth joint `by` along its normal. A
    /// corner that turns inward is left out, since no outline reaches its
    /// farthest at one. The turn at a fit's end is its first or last chord's.
    pub(super) fn outset_corners(&self, by: f64) -> Vec<(P2, P2)> {
        let side = self.area.signum();
        let outward = |along: P2| [side * along[1], -side * along[0]];
        let count = self.segments.len();
        (0..count)
            .filter_map(|i| {
                let arriving = outward(self.segments[i].directions().1);
                let leaving = outward(self.segments[(i + 1) % count].directions().0);
                let turns_inward = side * (arriving[0] * leaving[1] - arriving[1] * leaving[0]) < -1e-9;
                let share = 1.0 + arriving[0] * leaving[0] + arriving[1] * leaving[1];
                let at = self.segments[i].end();
                (!turns_inward).then(|| (at, [0, 1].map(|axis| at[axis] + by * (arriving[axis] + leaving[axis]) / share)))
            })
            .collect()
    }
}

/// What a step of `by` is called where it is written: inward over zero,
/// outward under it.
pub(super) fn step_name(by: f64) -> &'static str {
    if by < 0.0 {
        "outset"
    } else {
        "inset"
    }
}

/// `[{ inset: of, by }]` or `[{ outset: of, by }]`: the outline resolved, then
/// marked for the kernel to step. The polygon checks the outline would get on its
/// own run here, so a crossed outline is refused by name rather than by the
/// kernel's validity check on the inset.
pub(super) fn resolve_inset(of: &[SectionEntry], by: f64, what: &str, crossings: bool) -> Result<Section, String> {
    let step = step_name(by);
    if by == 0.0 {
        return Err(format!("{what}: an {step} steps the outline by a distance in mm, which must be more than 0; got {by}"));
    }
    let outline = resolve_checking(of, &format!("{what}'s {step} outline"), crossings, true)?;
    if let Some(first) = outline.inset {
        return Err(match ((by + first) * 1e6).round() / 1e6 {
            total if total == 0.0 => format!("{what} steps an outline {first} mm and back again; use the outline itself"),
            total => format!(
                "{what} steps an outline that is already stepped; step it once, by the two together: {}(outline, {})",
                step_name(total),
                total.abs()
            ),
        });
    }
    if let Some(points) = &outline.polygon {
        if !polygon_is_convex(points) {
            if let Some((i, j)) = polygon_self_intersection(points) {
                return Err(format!(
                    "{what}'s {step} outline crosses itself: the edge from point {i} and the edge from point {j} meet. List the points in order around the outline so no two edges touch except at the corner they share"
                ));
            }
        }
    }
    let stepped = Section { segments: outline.segments, area: outline.area, polygon: None, inset: Some(by), held: outline.held, closed: true };
    if let Some(out) = stepped.outset() {
        // A thousand times the distance out is a turn within 0.12° of straight back.
        let runs_out = |(at, lands): &(P2, P2)| !(dist(at, lands) < 1e3 * out);
        if let Some((corner, _)) = stepped.outset_corners(out).into_iter().find(runs_out) {
            return Err(format!(
                "{what}'s outset outline comes to a point at ({:.2}, {:.2}), and an outset keeps a corner sharp, so that one would run out without end; round it, {{ at: [x, y], round: r }}",
                corner[0], corner[1]
            ));
        }
    }
    Ok(stepped)
}

#[cfg(test)]
mod tests {
    use super::super::resolve;
    use super::*;

    fn entries(json: &str) -> Vec<SectionEntry> {
        serde_json::from_str(json).unwrap()
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn an_inset_is_a_whole_section_and_keeps_its_outlines_bounds() {
        let section = resolve(&entries(r#"[{"inset":[[0,0],[10,0],[10,10],[0,10]],"by":2}]"#), "p").unwrap();
        assert_eq!(section.inset, Some(2.0));
        assert_eq!(section.segments.len(), 4);
        assert!(!section.is_polygon(), "an inset is not the polygon it steps in from");
        let (lo, hi) = section.bounds();
        assert!(close(lo[0], 0.0, 1e-12) && close(hi[1], 10.0, 1e-12));
        let err = resolve(&entries(r#"[[0,0],{"inset":[[0,0],[10,0],[0,10]],"by":2},[10,0],[0,10]]"#), "p").unwrap_err();
        assert!(err.contains("whole section"), "{err}");
        let err = resolve(&entries(r#"[{"inset":[[0,0],[10,10],[10,0],[0,10]],"by":1}]"#), "p").unwrap_err();
        assert!(err.contains("crosses itself"), "{err}");
    }

    #[test]
    fn an_outset_is_bounded_by_where_its_corners_land() {
        let outset = |outline: &str, by: f64| resolve(&entries(&format!(r#"[{{"outset":{outline},"by":{by}}}]"#)), "p");
        // A square's corners stay corners, 2·√2 out, either way round it is drawn.
        for square in ["[[0,0],[10,0],[10,10],[0,10]]", "[[0,0],[0,10],[10,10],[10,0]]"] {
            let section = outset(square, 2.0).unwrap();
            assert_eq!(section.inset, Some(-2.0));
            let (lo, hi) = section.bounds();
            assert!(close(lo[0], -2.0, 1e-9) && close(lo[1], -2.0, 1e-9) && close(hi[0], 12.0, 1e-9) && close(hi[1], 12.0, 1e-9), "{lo:?} {hi:?}");
            assert!(close(section.reach(), 12.0 * 2f64.sqrt(), 1e-9) && close(section.leftmost(), -2.0, 1e-9));
        }
        // A rounded corner is the same arc 2 further out.
        let rounded = outset(r#"[{"at":[-10,-10],"round":4},{"at":[10,-10],"round":4},{"at":[10,10],"round":4},{"at":[-10,10],"round":4}]"#, 2.0).unwrap();
        let diagonal = rounded.extent_along([std::f64::consts::FRAC_1_SQRT_2; 2]);
        assert!(close(rounded.bounds().1[0], 12.0, 1e-9) && close(diagonal, 6.0 * 2f64.sqrt() + 6.0, 1e-9), "{diagonal}");
        // The inward corner of an L reaches nothing.
        let l = outset("[[0,0],[30,0],[30,10],[10,10],[10,25],[0,25]]", 1.0).unwrap();
        assert!(close(l.bounds().1[0], 31.0, 1e-9) && close(l.bounds().1[1], 26.0, 1e-9), "{:?}", l.bounds());
        let json = r#"[{"outset":[[0.0,0.0],[10.0,0.0],[0.0,10.0]],"by":1.5}]"#;
        assert_eq!(serde_json::to_string(&entries(json)).unwrap(), json);
    }

    #[test]
    fn an_outset_that_would_run_out_without_end_is_refused() {
        let needle = entries(r#"[{"outset":[[0,0],[100,0],[0,0.1]],"by":1}]"#);
        let err = resolve(&needle, "p").unwrap_err();
        assert!(err.contains("(100.00, 0.00)") && err.contains("round: r"), "{err}");
        let err = resolve(&entries(r#"[{"outset":[{"inset":[[0,0],[10,0],[0,10]],"by":1}],"by":3}]"#), "p").unwrap_err();
        assert!(err.contains("outset(outline, 2)"), "{err}");
    }
}
