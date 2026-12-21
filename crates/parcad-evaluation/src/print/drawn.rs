//! Places a drawing is finer than a nozzle, where the printed object is whole:
//! a sharp corner of an outline, and a colour running out against its neighbour.

use super::*;

/// How far from the way up a drawn corner's edge may lean and still put the
/// same point in every layer.
const CORNER_UP_DEG: f64 = 1.0;

/// A feather, or a sliver at the point of a wedge, that is a corner one
/// outline drew, standing the way the part prints, whose point a slicer
/// leaves off by at most [`CORNER_MAX_TIP_MM`]:
/// every layer has the same point and stops that far short of it, nothing
/// comes loose and no two spaces join. A cut that grazed a feature joins
/// faces of two makers and is never one (`DrawnCorner`).
pub(super) fn corner_in_plan(sample: &ThicknessSample, overhang: &[Overhang]) -> Option<DrawnCorner> {
    let corner = sample.corner.filter(|c| sample.kind != ThinKind::Edge && c.tip_mm <= CORNER_MAX_TIP_MM)?;
    let up = overhang.iter().find(|o| o.body == sample.body)?.up;
    let along: f64 = (0..3).map(|i| corner.along[i] * up[i]).sum();
    (along.abs() >= CORNER_UP_DEG.to_radians().cos()).then_some(corner)
}

/// What a thin place of one colour is in the object it is printed as a part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InObject {
    /// The neighbour is a wall by itself: nothing here is thin.
    Whole,
    /// No line of this colour is laid here, and the neighbour's is.
    Unlaid,
}

/// Whether a body printed together with this one carries the wall here
/// ([`parcad_occt::protocol::Beside`]): it has to be as thick as the wall
/// would have to be. `None` where there is no such body, or it is thin too,
/// and the place is judged as any other.
pub(super) fn in_object(sample: &ThicknessSample) -> Option<InObject> {
    let beside = sample.beside.as_ref()?;
    if sample.thickness_mm >= FLOOR_MM {
        return (beside.thickness_mm >= MINIMUM_MM).then_some(InObject::Whole);
    }
    (beside.thickness_mm >= FLOOR_MM).then_some(InObject::Unlaid)
}

impl PrintFinding {
    /// A body's drawn corners in plan, as one line: how many, how much of a
    /// point the slicer leaves off at most, and the sharpest of them.
    pub(super) fn corners(list: &[(&ThicknessSample, DrawnCorner)], snapshot: &EvaluationSnapshot) -> Self {
        let (sharpest, _) = list.iter().min_by(|a, b| a.0.wedge_deg.unwrap_or(0.0).total_cmp(&b.0.wedge_deg.unwrap_or(0.0))).expect("one corner at least");
        let most = list.iter().map(|(_, c)| c.tip_mm).fold(0.0, f64::max);
        let mut finding = Self::thin(sharpest, snapshot);
        let [a, b] = finding.between.clone().unwrap_or_default();
        let at = finding.at.unwrap_or_default();
        let body = sharpest.body.as_deref().map(|b| format!(" of body `{b}`")).unwrap_or_default();
        let count = if list.len() == 1 { "a corner".to_string() } else { format!("{} corners", list.len()) };
        finding.what = format!(
            "{count}{body} drawn sharper than a nozzle lays: in every layer the slicer stops up to {} mm short of the point, the sharpest {}° where {a} meets {b} at [{}, {}, {}]",
            round_mm(most),
            sharpest.wedge_deg.map(|d| format!("{d:.1}")).unwrap_or_else(|| "?".into()),
            at[0], at[1], at[2],
        );
        finding.fix = "nothing to change unless a point matters; round it in the outline to print it whole".into();
        finding.thin_kind = Some("corner");
        finding
    }

    /// Every place a colour is too narrow to lay against a neighbour that is
    /// not, as one line: in which colours, the longest of them, and where.
    pub(super) fn unlaid(list: &[&ThicknessSample], snapshot: &EvaluationSnapshot) -> Self {
        let run = |s: &ThicknessSample| s.extent_mm.map_or(0.0, |e| e.into_iter().fold(0.0, f64::max));
        let longest = list.iter().max_by(|a, b| run(a).total_cmp(&run(b))).expect("one place at least");
        let mut finding = Self::thin(longest, snapshot);
        let mut colours: Vec<&str> = list.iter().filter_map(|s| s.body.as_deref()).collect();
        colours.sort_unstable();
        colours.dedup();
        let named: Vec<String> = colours.iter().map(|b| format!("`{b}`")).collect();
        let at = finding.at.unwrap_or_default();
        let places = if list.len() == 1 { "a place".to_string() } else { format!("{} places", list.len()) };
        let beside = longest.beside.as_ref().map(|b| format!(" beside `{}`", b.body)).unwrap_or_default();
        finding.what = format!(
            "{places} in {} where the colour runs out under {FLOOR_MM} mm against the one beside it: a nozzle lays no line that narrow, and the print is whole there, in the other colour. The longest spans {} mm, at [{}, {}, {}]{beside}",
            named.join(", "),
            round_mm(run(longest)),
            at[0], at[1], at[2],
        );
        finding.fix = "nothing to change unless one of those points matters; a larger drawing, or svg()'s { width }, keeps more of each".into();
        finding.thin_kind = Some("colour");
        finding
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{sample, snapshot, sweep_of};
    use super::*;
    use parcad_occt::protocol::Beside;

    /// A thin place of `body` at `x`, where `back` is `beside` mm thick.
    fn place(kind: ThinKind, thickness_mm: f64, body: &str, x: f64, beside: f64) -> ThicknessSample {
        ThicknessSample {
            at: [x, 0.0, 3.0],
            extent_mm: Some([x, 0.1, 1.2]),
            beside: Some(Beside { body: "back".into(), thickness_mm: beside }),
            ..sample(kind, thickness_mm, ("face", "face"), Some(body))
        }
    }

    fn check(spots: Vec<ThicknessSample>) -> PrintCheck {
        let mut snapshot = snapshot();
        snapshot.collisions.clear();
        judge(&snapshot, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(spots)).unwrap().unwrap()
    }

    #[test]
    fn a_colour_running_out_against_a_thick_one_is_told_and_not_refused() {
        let check = check(vec![
            place(ThinKind::Feather, 0.0, "wing", 1.0, 0.8),
            place(ThinKind::Wall, 0.1, "tail", 7.0, 0.35),
            place(ThinKind::Wall, 0.5, "tail", 9.0, 0.8),
        ]);
        assert_eq!((check.verdict, check.failed.len(), check.flagged.len()), ("flagged", 0, 1), "{:?}", check.flagged);
        assert_eq!(
            check.flagged[0].what,
            "2 places in `tail`, `wing` where the colour runs out under 0.3 mm against the one beside it: a nozzle lays no line \
             that narrow, and the print is whole there, in the other colour. The longest spans 7 mm, at [7, 0, 3] beside `back`"
        );
        assert_eq!(check.flagged[0].thin_kind, Some("colour"));
        assert!(check.thinnest.is_none(), "the print has no thin wall to name: {:?}", check.thinnest);
    }

    #[test]
    fn a_neighbour_that_is_thin_too_excuses_nothing() {
        let bare = ThicknessSample { beside: None, ..place(ThinKind::Wall, 0.1, "fin", 2.0, 0.0) };
        for (spot, verdict) in [
            (place(ThinKind::Wall, 0.1, "lip", 1.0, 0.2), "failed"),
            (place(ThinKind::Feather, 0.0, "lip", 1.0, 0.29), "failed"),
            (place(ThinKind::Wall, 0.5, "lip", 1.0, 0.6), "flagged"),
            (bare.clone(), "failed"),
        ] {
            let check = check(vec![spot]);
            assert_eq!(check.verdict, verdict);
            assert!(check.failed.iter().chain(&check.flagged).all(|f| f.thin_kind != Some("colour")));
        }
        let both = check(vec![place(ThinKind::Feather, 0.0, "wing", 1.0, 0.8), bare]);
        assert_eq!((both.verdict, both.failed.len(), both.flagged.len()), ("failed", 1, 1), "a real wall among the tips still fails");
        assert_eq!(both.thinnest.and_then(|t| t.body).as_deref(), Some("fin"));
    }
}
