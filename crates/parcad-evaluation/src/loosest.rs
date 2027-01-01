//! How loosely one body of a pair stands in a hole of the other.
//! docs/PERCEPTION.md §55.

use crate::{round_mm, round_point, BodyFit};
use parcad_occt::protocol::{LoosestGap, WidestGap, FITS_FROM};

/// The gaps that say how a pair fits: of the holes a body of it is what the
/// hole is for, or of the one it fills most where it fills none; and of what
/// is on the same axis, however wide: a clevis whose second lug is bored far
/// too big is no better for the first. A post in some other box is no fit.
pub(crate) fn gaps_of_the_fit<'a>(gaps: &'a [LoosestGap], a: &str, b: &str) -> Vec<&'a LoosestGap> {
    let of_the_pair = |gap: &&LoosestGap| (gap.hole == a && gap.body == b) || (gap.hole == b && gap.body == a);
    let pair: Vec<&LoosestGap> = gaps.iter().filter(of_the_pair).collect();
    let fills = |gap: &LoosestGap| gap.widest.as_ref().map_or(1.0, |widest| widest.fills);
    let most = pair.iter().map(|gap| fills(gap)).fold(0.0, f64::max);
    let fits: Vec<u32> = pair.iter().filter(|gap| fills(gap) >= most.min(FITS_FROM)).map(|gap| gap.on_axis).collect();
    pair.into_iter().filter(|gap| fits.contains(&gap.on_axis)).collect()
}

/// The widest gap round one body of a pair in the holes of the other it fits.
pub fn loosest_fit<'a>(gaps: &'a [LoosestGap], a: &str, b: &str) -> Option<&'a WidestGap> {
    gaps_of_the_fit(gaps, a, b).into_iter().filter_map(|gap| gap.widest.as_ref()).max_by(|x, y| x.mm.total_cmp(&y.mm))
}

impl BodyFit {
    pub(crate) fn with_loosest(mut self, gaps: &[LoosestGap]) -> Self {
        let widest = loosest_fit(gaps, &self.a, &self.b);
        self.loosest_mm = widest.map(|widest| round_mm(widest.mm));
        self.loosest_at_mm = widest.map(|widest| widest.at_mm.map(round_point));
        self.is_uncut = gaps_of_the_fit(gaps, &self.a, &self.b).iter().any(|gap| gap.widest.is_none());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_lug_beside_a_good_one_counts_and_a_post_in_another_box_does_not() {
        let gap = |on_axis: u32, mm: f64, fills: f64| LoosestGap {
            hole: "clevis".into(),
            body: "pin".into(),
            on_axis,
            walls: Vec::new(),
            widest: Some(WidestGap { mm, at_mm: [[0.0; 3]; 2], fills }),
        };
        let worst = |gaps: &[LoosestGap]| loosest_fit(gaps, "pin", "clevis").map(|widest| widest.mm);
        assert_eq!(worst(&[gap(0, 0.1, 0.92), gap(0, 1.5, 0.39)]), Some(1.5), "two lugs");
        assert_eq!(worst(&[gap(0, 0.1, 0.92), gap(1, 20.0, 0.05)]), Some(0.1), "a post elsewhere");
        assert_eq!(worst(&[gap(0, 0.2, 0.2), gap(1, 20.0, 0.05)]), Some(0.2), "a lip in four pieces");
        assert_eq!(worst(&[]), None);
    }
}
