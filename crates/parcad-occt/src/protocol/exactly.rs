//! Which of a part's body pairs are measured, and which are only bounded.

use super::BodyFit;
use serde::{Deserialize, Serialize};

/// Which body pairs an evaluate measures exactly. Every other pair is
/// bounded instead, [`BodyFit::clearance_at_least_mm`]: clear by at least
/// the gap between boxes that hold each face, with neither body holding the
/// other. A pair that could touch or interfere is always measured.
/// docs/DEV_GOTCHAS.md, "Only the nearest body pairs are measured exactly".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Exactly {
    /// How many of the nearest clear pairs are measured, in each group a
    /// reader ranks: the pairs with a body of the part in them, the pairs of
    /// two references, and the pairs of each body in `bodies`.
    pub nearest: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<String>,
    /// Pairs measured however far apart: the ones a check reads. A pair of
    /// two bodies in `bodies` is measured too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<[String; 2]>,
}

/// How far past the figure a bound must lie to settle that its pair ranks
/// after it. A reader ranks clearances rounded to the micrometre, so two
/// under one apart can rank either way; and a bound this close to zero
/// could still be a touch.
pub const SETTLED_BY_MM: f64 = 2e-3;

impl Exactly {
    /// Every pair, measured: what [`super::Request::exactly`] absent asks for.
    pub fn every() -> Self {
        Self { nearest: usize::MAX, ..Self::default() }
    }

    /// For each of `fits`, whether it is a bound this wants measured: one
    /// near enough to touch, a pair it names, or one that could still be
    /// among the `nearest` clear pairs of a group it is in. A bound is never
    /// wanted for being far, so measuring more pairs only settles others.
    pub fn wanted(&self, fits: &[BodyFit], reference: &dyn Fn(&str) -> bool) -> Vec<bool> {
        let measured = self.measured(fits, reference);
        fits.iter().map(|fit| self.wants(fit, &measured, reference)).collect()
    }

    /// The [`Exactly::wanted`] pairs sure to be measured whatever the others
    /// come to, nearest bound first and the first listed of equal ones: so
    /// none has to wait for another, and measuring them all is no more than
    /// measuring one at a time would have. Empty once every pair is settled.
    pub fn sure(&self, fits: &[BodyFit], reference: &dyn Fn(&str) -> bool) -> Vec<usize> {
        let mut measured = self.measured(fits, reference);
        let bound = |i: usize| fits[i].clearance_at_least_mm.unwrap_or(0.0);
        let mut order: Vec<usize> = (0..fits.len()).filter(|&i| fits[i].clearance_at_least_mm.is_some()).collect();
        order.sort_by(|&i, &j| bound(i).total_cmp(&bound(j)));
        order.retain(|&i| {
            let wanted = self.wants(&fits[i], &measured, reference);
            if wanted {
                // The least it can come to, which settles the most of the pairs after it.
                self.groups(&fits[i], reference).for_each(|group| measured[group].add(bound(i)));
            }
            wanted
        });
        order
    }

    /// The groups of [`Exactly::nearest`] a pair is ranked in.
    fn groups<'a>(&'a self, fit: &'a BodyFit, reference: &dyn Fn(&str) -> bool) -> impl Iterator<Item = usize> + 'a {
        let references = reference(&fit.a) && reference(&fit.b);
        let bodies = self.bodies.iter().enumerate().filter(|(_, body)| **body == fit.a || **body == fit.b);
        std::iter::once(references as usize).chain(bodies.map(|(i, _)| i + 2))
    }

    /// The clear pairs measured so far, by group.
    fn measured(&self, fits: &[BodyFit], reference: &dyn Fn(&str) -> bool) -> Vec<Nearest> {
        let mut measured = vec![Nearest { most: self.nearest, clearances: Vec::new() }; self.bodies.len() + 2];
        for fit in fits.iter().filter(|fit| fit.clearance_at_least_mm.is_none() && fit.verdict == "clear") {
            self.groups(fit, reference).for_each(|group| measured[group].add(fit.clearance_mm.unwrap_or(0.0)));
        }
        measured
    }

    fn wants(&self, fit: &BodyFit, measured: &[Nearest], reference: &dyn Fn(&str) -> bool) -> bool {
        let Some(bound) = fit.clearance_at_least_mm else { return false };
        bound <= SETTLED_BY_MM
            || self.names(fit)
            || self.groups(fit, reference).any(|group| !measured[group].last().is_some_and(|last| last < bound - SETTLED_BY_MM))
    }

    fn names(&self, fit: &BodyFit) -> bool {
        self.pairs.iter().any(|[x, y]| (*x == fit.a && *y == fit.b) || (*x == fit.b && *y == fit.a))
            || (self.bodies.contains(&fit.a) && self.bodies.contains(&fit.b))
    }
}

/// The `most` least clearances of one group, in order.
#[derive(Clone)]
struct Nearest {
    most: usize,
    clearances: Vec<f64>,
}

impl Nearest {
    fn add(&mut self, clearance: f64) {
        // Every pair is wanted then, and none is ranked.
        if self.most == usize::MAX {
            return;
        }
        let at = self.clearances.partition_point(|kept| *kept <= clearance);
        self.clearances.insert(at, clearance);
        self.clearances.truncate(self.most);
    }

    /// The `most`-th, once there are that many.
    fn last(&self) -> Option<f64> {
        match self.most {
            0 => Some(f64::NEG_INFINITY),
            most => self.clearances.get(most - 1).copied(),
        }
    }
}
