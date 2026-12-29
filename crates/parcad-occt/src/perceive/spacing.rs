//! The one spacing every body of a part is sampled at, taken from a ladder of
//! fixed steps. A body's sweep is kept across edits, and it can be read again
//! only at the spacing it was made at: on a ladder, an edit to one body leaves
//! the part on the same step nearly always, where the finest spacing that fits
//! would move with every edit. docs/PERCEPTION.md §5, "Where it measures from".

use super::sample_count;
use opencascade::mesh::Mesh;
use std::collections::HashMap;

/// From one step to the next. Samples go as the inverse square of the spacing,
/// so a budget is filled to a tenth, as [`super::plan_spacing`] fills it.
const STEP: f64 = 1.05;

/// The spacing at `step` of the ladder, in mm.
pub(super) fn spacing_at(step: i32) -> f64 {
    STEP.powi(step)
}

/// What one body takes of a budget, kept with the body so that planning a part
/// again meshes only what changed.
#[derive(Clone, Default)]
pub(super) struct Share {
    area: f64,
    faces: usize,
    /// Samples it takes, by step.
    counts: HashMap<i32, usize>,
}

impl Share {
    pub(super) fn of(mesh: &Mesh) -> Self {
        let corner = |i: usize| mesh.vertices[mesh.indices[i]];
        let area = (0..mesh.indices.len() / 3)
            .map(|t| 0.5 * (corner(3 * t + 1) - corner(3 * t)).cross(corner(3 * t + 2) - corner(3 * t)).length())
            .sum();
        let faces = mesh.faces.iter().filter(|run| run.count > 0).count();
        Self { area, faces, counts: HashMap::new() }
    }

    pub(super) fn count(&self, step: i32) -> Option<usize> {
        self.counts.get(&step).copied()
    }

    pub(super) fn set_count(&mut self, step: i32, samples: usize) {
        self.counts.insert(step, samples);
    }

    /// Samples at `step`, or where that was not counted, one for each face.
    pub(super) fn weight(&self, step: i32) -> usize {
        self.count(step).unwrap_or(self.faces)
    }
}

pub(super) fn count_at(mesh: &Mesh, step: i32) -> usize {
    sample_count(std::slice::from_ref(mesh), spacing_at(step))
}

/// The finest step whose samples, `count` of them over the whole part, fit
/// `max`: from `finest` mm up to `coarsest`. A face takes a sample at any
/// spacing, so a part of as many faces as `max` is sampled at the coarsest.
///
/// It depends on the part alone, never on what was swept before it.
pub(super) fn finest_step(shares: &[&Share], max: usize, finest: f64, coarsest: f64, mut count: impl FnMut(i32) -> usize) -> i32 {
    let step_of = |spacing: f64| spacing.ln() / STEP.ln();
    let low = step_of(finest).floor() as i32;
    let high = step_of(coarsest.max(finest)).ceil() as i32;
    let faces: usize = shares.iter().map(|share| share.faces).sum();
    if faces >= max || low >= high {
        return high.max(low);
    }
    // Cells a spacing / √3 across cover an area A about 3A / s² times.
    let area: f64 = shares.iter().map(|share| share.area).sum();
    let spare = (max - faces) as f64;
    let mut at = step_of((3.0 * area / spare).sqrt()).round() as i32;
    let (mut over, mut fits) = (low - 1, high);
    let mut tries = 0;
    while fits - over > 1 {
        at = at.clamp(over + 1, fits - 1);
        let samples = count(at);
        if samples <= max {
            fits = at;
        } else {
            over = at;
        }
        tries += 1;
        at = if tries < 6 {
            let taken = samples.saturating_sub(faces) as f64;
            (at as f64 + 0.5 * step_of(taken / spare)).round() as i32
        } else {
            over + (fits - over) / 2
        };
    }
    fits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part of `faces` faces whose samples thin out as the spacing squared.
    fn found(faces: usize, area: f64, max: usize) -> (i32, usize, impl Fn(i32) -> usize) {
        let samples = move |step: i32| faces + (3.0 * area / spacing_at(step).powi(2)) as usize;
        let share = Share { area, faces, counts: HashMap::new() };
        let mut tries = 0;
        let step = finest_step(&[&share], max, 0.5, 500.0, |step| {
            tries += 1;
            samples(step)
        });
        (step, tries, samples)
    }

    #[test]
    fn the_step_is_the_finest_that_fits_the_budget_and_fills_nine_tenths_of_it() {
        for (faces, area, max) in [(6, 5e4, 2000), (300, 2e5, 6000), (1900, 1e5, 2000), (40, 9e5, 6000)] {
            let (step, tries, samples) = found(faces, area, max);
            assert!(samples(step) <= max && samples(step - 1) > max, "{faces} faces: step {step} takes {}", samples(step));
            assert!(samples(step) - faces >= (max - faces) * 9 / 10, "{faces} faces: {} of {max}", samples(step));
            assert!(tries <= 12, "{faces} faces: {tries} tries");
        }
    }

    #[test]
    fn a_part_the_budget_covers_is_sampled_at_the_finest_and_one_it_cannot_at_the_coarsest() {
        let (step, ..) = found(6, 100.0, 6000);
        assert!(spacing_at(step) <= 0.5 && spacing_at(step) * STEP > 0.5);
        let (step, ..) = found(5000, 1e5, 2000);
        assert!(spacing_at(step) >= 500.0);
    }
}
