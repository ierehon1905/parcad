//! What stands in a part's openings, and how loosely: a body one of its checks
//! names with the opening's own. docs/PERCEPTION.md §54.

use super::loosest::{self, Hole, InLine, Uncut};
use super::{CLASSIFY_MM, HELD_AT};
use crate::perceive::Body;
use crate::protocol::{about, breadcrumb, LoosestGap, OpeningMeasure, WidestGap};
use crate::threads::side_by_side;
use glam::DVec3;
use opencascade::primitives::{Compound, Face, PointState, Shape, SolidProbe};
use parcad_core::checks::{Check, CheckKind};
use parcad_core::graph::Doc;
use std::collections::{BTreeMap, BTreeSet};

/// A body of the part and its openings, none where they were not read.
pub struct Opened<'a> {
    pub body: &'a Body<'a>,
    pub reference: bool,
    /// Where the part's face numbers begin for it.
    pub first_face: usize,
    /// Its faces numbered from its own first.
    pub openings: Option<Vec<OpeningMeasure>>,
}

/// The pairs a check holds at one pose, whose widest gap is measured.
pub struct PairsHeld(Vec<[String; 2]>);

impl PairsHeld {
    pub fn of(doc: &Doc) -> Self {
        let names = doc.names();
        let held = |check: &&Check| matches!(check.kind(), Ok(CheckKind::Clear | CheckKind::Touching));
        let mut pairs: Vec<[String; 2]> = doc.checks.iter().filter(held).flat_map(|check| check.pairs(&names)).collect();
        pairs.sort();
        pairs.dedup();
        Self(pairs)
    }

    pub fn names(&self, body: &str) -> bool {
        self.0.iter().flatten().any(|name| name == body)
    }
}

/// The part's own openings with what stands in each, and the widest gap round
/// each body a check holds in a hole of another, whatever order they were measured in.
pub fn with_what_stands_in(opened: Vec<Opened>, doc: &Doc, held: &PairsHeld, one_at_a_time: bool) -> (Vec<OpeningMeasure>, Vec<LoosestGap>) {
    let bodies: Vec<&Body> = opened.iter().map(|one| one.body).collect();
    let first_faces: Vec<Option<usize>> = opened.iter().map(|one| one.openings.is_some().then_some(one.first_face)).collect();
    // A reference's are read for the pairs alone, and listed after the part's own.
    let (own, of_references): (Vec<Opened>, Vec<Opened>) = opened.into_iter().partition(|one| !one.reference);
    let numbered = |one: Opened| {
        let first_face = one.first_face as u32;
        let mut openings = one.openings.unwrap_or_default();
        openings.iter_mut().flat_map(|opening| &mut opening.faces).for_each(|face| *face += first_face);
        openings
    };
    let mut every: Vec<OpeningMeasure> = own.into_iter().flat_map(numbered).collect();
    let of_the_part = every.len();
    every.extend(of_references.into_iter().flat_map(numbered));
    if every.is_empty() || doc.checks.is_empty() {
        return (every, Vec::new());
    }

    breadcrumb("finding what stands in the openings");
    let held_in = what_stands_in(&every, &bodies, doc, one_at_a_time);
    for (opening, held) in every.iter_mut().zip(held_in) {
        opening.holds = held;
    }
    // What no check names may still stand in a hole: a key let into its keyway.
    let boxes = bodies.iter().map(|body| (!held.0.is_empty()).then(|| body.shape.bounds_enclosing()).flatten()).collect();
    let part = Standing { openings: &every, bodies: &bodies, first_faces: &first_faces, boxes };
    let fits = part.loosest_in_each(held, one_at_a_time);
    let mut gaps = Vec::new();
    let mut axes = 0;
    for fit in fits {
        for (of, gap) in fit.gaps {
            for opening in of {
                if !every[opening].holds.contains(&gap.body) {
                    every[opening].holds.push(gap.body.clone());
                }
            }
            gaps.push(LoosestGap { on_axis: axes + gap.on_axis, ..gap });
        }
        axes += fit.axes;
    }
    every.truncate(of_the_part);
    (every, gaps)
}

/// For each opening the bodies standing in it that one of the part's checks
/// names with the opening's own: a body whose fit there is measured is what
/// the opening is for.
fn what_stands_in(openings: &[OpeningMeasure], bodies: &[&Body], doc: &Doc, one_at_a_time: bool) -> Vec<Vec<String>> {
    let names = doc.names();
    let linkages = doc.linkages().unwrap_or_default();
    let read: BTreeSet<[String; 2]> = doc.checks.iter().flat_map(|check| check.pairs_read(&names, &linkages, &doc.checks)).collect();
    let mut beside: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for [a, b] in &read {
        beside.entry(a).or_default().insert(b);
        beside.entry(b).or_default().insert(a);
    }
    let boxed: Vec<_> = bodies.iter().filter_map(|b| Some((b.name.filter(|name| beside.contains_key(name))?, b.shape, b.shape.bounds_enclosing()?))).collect();
    let of_bodies: BTreeMap<&str, Vec<usize>> = (0..openings.len()).filter_map(|i| Some((openings[i].body.as_deref()?, i))).fold(BTreeMap::new(), |mut of, (body, i)| {
        of.entry(body).or_insert_with(Vec::new).push(i);
        of
    });

    struct Read<'a> {
        openings: &'a [OpeningMeasure],
        boxed: Vec<(&'a str, &'a Shape, (DVec3, DVec3))>,
        beside: BTreeMap<&'a str, BTreeSet<&'a str>>,
    }
    // A finished shape is only asked about points here.
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn of_one_body(&self, (own, of_own): &(&str, Vec<usize>)) -> Vec<(usize, Vec<String>)> {
            let Some(named_with) = self.beside.get(own) else { return Vec::new() };
            let partners: Vec<_> = self.boxed.iter().filter(|(name, ..)| name != own && named_with.contains(name)).collect();
            // Loading a body of free-form faces costs far more than a point asked of it.
            let mut loaded: BTreeMap<&str, SolidProbe> = BTreeMap::new();
            let mut held = Vec::new();
            for &i in of_own {
                let points = where_it_would_stand(&self.openings[i]);
                let mut stands = Vec::new();
                for (name, shape, (lo, hi)) in &partners {
                    let near: Vec<DVec3> = points.iter().copied().filter(|p| p.cmpge(*lo).all() && p.cmple(*hi).all()).collect();
                    if near.is_empty() {
                        continue;
                    }
                    let probe = loaded.entry(name).or_insert_with(|| shape.solid_probe());
                    // One at a time: the centre settles most, and on a threaded body each costs 20 ms.
                    if near.iter().any(|p| probe.classify_points(std::slice::from_ref(p), CLASSIFY_MM).contains(&PointState::Inside)) {
                        stands.push(name.to_string());
                    }
                }
                held.push((i, stands));
            }
            held
        }
    }
    let work = Read { openings, boxed, beside };
    let jobs: Vec<(&str, Vec<usize>)> = of_bodies.into_iter().collect();
    let done: Vec<Vec<(usize, Vec<String>)>> =
        if one_at_a_time { jobs.iter().map(|job| work.of_one_body(job)).collect() } else { side_by_side(jobs, |job| work.of_one_body(&job)) };
    let mut holds = vec![Vec::new(); openings.len()];
    for (i, stands) in done.into_iter().flatten() {
        holds[i] = stands;
    }
    holds
}

/// A part's bodies with their openings numbered as the part's.
struct Standing<'a> {
    openings: &'a [OpeningMeasure],
    bodies: &'a [&'a Body<'a>],
    /// None for a body whose openings were not read.
    first_faces: &'a [Option<usize>],
    /// Every body's own, read where a check holds a pair at all.
    boxes: Vec<Option<(DVec3, DVec3)>>,
}

// A shape is only copied from more than one thread: `loosest.rs` cuts no other.
unsafe impl Sync for Standing<'_> {}

/// One body against the holes of another it comes into.
struct Fit {
    hole: String,
    held: String,
    /// The body's place among the part's, and its own box.
    inside: usize,
    bounds: (DVec3, DVec3),
    holes: Vec<Hole>,
}

// As for `Standing`.
unsafe impl Send for Fit {}

/// The gaps of one [`Fit`], each with the openings it is in, its axes numbered from 0.
struct Gaps {
    gaps: Vec<(Vec<usize>, LoosestGap)>,
    axes: u32,
}

impl Standing<'_> {
    /// The widest gap round each body in a hole of another, in the order of the pairs.
    fn loosest_in_each(&self, pairs: &PairsHeld, one_at_a_time: bool) -> Vec<Gaps> {
        let mut faces: BTreeMap<usize, Vec<Face>> = BTreeMap::new();
        let fits: Vec<Fit> = pairs.0.iter().flat_map(|[a, b]| [(a, b), (b, a)]).filter_map(|(hole, held)| self.fit(hole, held, &mut faces)).collect();
        if one_at_a_time || fits.len() < 2 {
            return fits.iter().map(|fit| self.gaps_of(fit, one_at_a_time)).collect();
        }
        let mut done = side_by_side(fits.into_iter().enumerate().collect(), |(at, fit)| (at, self.gaps_of(&fit, false)));
        done.sort_by_key(|(at, _)| *at);
        done.into_iter().map(|(_, gaps)| gaps).collect()
    }

    /// `held` against the holes of `hole` it comes into, if any. `faces` keeps the faces of each body with holes.
    fn fit(&self, hole: &str, held: &str, faces: &mut BTreeMap<usize, Vec<Face>>) -> Option<Fit> {
        let place = |name: &str| self.bodies.iter().position(|b| b.name == Some(name));
        let (of, inside) = (place(hole)?, place(held)?);
        let bounds = self.boxes[inside]?;
        let first_face = self.first_faces[of]?;
        let own: Vec<usize> = (0..self.openings.len()).filter(|&i| self.openings[i].body.as_deref() == Some(hole)).collect();
        let lines: Vec<InLine> = InLine::of(self.openings, &own).into_iter().filter_map(|line| line.reached_by(bounds)).collect();
        if lines.is_empty() {
            return None;
        }
        let faces = faces.entry(of).or_insert_with(|| self.bodies[of].shape.faces().collect());
        let others: Vec<(usize, (DVec3, DVec3))> = (0..self.bodies.len()).filter(|i| ![of, inside].contains(i)).filter_map(|i| Some((i, self.boxes[i]?))).collect();
        let with_walls = |line: InLine| {
            let walls = self.walls_of(&line).into_iter().filter_map(|face| faces.get(face as usize - first_face).cloned()).map(Shape::from);
            let walls = Shape::from(Compound::from_shapes(walls));
            let beside = others.iter().filter(|(_, bounds)| line.has_in_reach(*bounds)).map(|(i, _)| *i).collect();
            Hole { line, walls, beside }
        };
        Some(Fit { hole: hole.to_owned(), held: held.to_owned(), inside, bounds, holes: lines.into_iter().map(with_walls).collect() })
    }

    /// In the part's face numbers.
    fn walls_of(&self, line: &InLine) -> Vec<u32> {
        line.openings().flat_map(|i| self.openings[i].faces.iter().copied()).collect()
    }

    fn gaps_of(&self, fit: &Fit, one_at_a_time: bool) -> Gaps {
        about(&format!("body {} in body {}", fit.held, fit.hole), || {
            breadcrumb("measuring the widest gap");
            let shapes: Vec<&Shape> = self.bodies.iter().map(|body| body.shape).collect();
            let found = loosest::Fit { shapes: &shapes, held: fit.inside, bounds: fit.bounds, holes: &fit.holes }.loosest(one_at_a_time);
            let mut numbers: Vec<u32> = Vec::new();
            let mut gaps = Vec::new();
            for (i, (Hole { line, .. }, found)) in fit.holes.iter().zip(found).enumerate() {
                let number = (0..i).find(|&j| fit.holes[j].line.is_in_line_with(line)).map_or(i as u32, |j| numbers[j]);
                numbers.push(number);
                let widest = match found {
                    Ok(None) => continue,
                    Ok(Some(widest)) => Some(WidestGap { mm: widest.mm, at_mm: widest.at.map(|p| p.to_array()), fills: widest.fills }),
                    Err(Uncut) => None,
                };
                let gap = LoosestGap { hole: fit.hole.clone(), body: fit.held.clone(), on_axis: number, walls: self.walls_of(line), widest };
                gaps.push((line.openings().collect(), gap));
            }
            Gaps { gaps, axes: fit.holes.len() as u32 }
        })
    }
}

/// Places a body standing in `opening` would fill one of.
fn where_it_would_stand(opening: &OpeningMeasure) -> [DVec3; 7] {
    let axis = DVec3::from(opening.axis);
    let centre = DVec3::from(opening.center);
    let (u, v) = axis.any_orthonormal_pair();
    let out = opening.bar_mm / 2.0 * HELD_AT;
    let part_way = axis * opening.depth_mm * 0.45;
    [centre, centre + u * out, centre - u * out, centre + v * out, centre - v * out, centre + part_way, centre - part_way]
}
