//! How loosely one body of a pair stands in a hole of the other.
//! docs/PERCEPTION.md §50.

use crate::{round_mm, round_point, BodyFit};
use parcad_occt::protocol::LoosestGap;

/// The widest gap round a body in the holes of the other of a pair it fits:
/// a post standing in a box fills little of it, and its gap is no fit's.
pub fn loosest_fit<'a>(gaps: &'a [LoosestGap], a: &str, b: &str) -> Option<&'a LoosestGap> {
    let of_the_pair = |gap: &&LoosestGap| (gap.hole == a && gap.body == b) || (gap.hole == b && gap.body == a);
    gaps.iter().filter(of_the_pair).filter(|gap| gap.fills >= FITS_FROM).max_by(|x, y| x.mm.total_cmp(&y.mm))
}

/// The share of a hole's section a body has to take up to be what the hole is for.
pub(crate) const FITS_FROM: f64 = 0.5;

impl BodyFit {
    pub(crate) fn with_loosest(mut self, gaps: &[LoosestGap]) -> Self {
        let gap = loosest_fit(gaps, &self.a, &self.b);
        self.loosest_mm = gap.map(|gap| round_mm(gap.mm));
        self.loosest_at_mm = gap.map(|gap| gap.at_mm.map(round_point));
        self
    }
}
