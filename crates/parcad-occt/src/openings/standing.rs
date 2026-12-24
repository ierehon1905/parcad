//! What stands in a part's openings, and how loosely: a body one of its checks
//! names with the opening's own. docs/PERCEPTION.md §49.

use super::loosest::{InLine, Sheets, Uncut};
use super::{openings, CLASSIFY_MM, HELD_AT};
use crate::perceive::Body;
use crate::protocol::{FaceSummary, LoosestGap, OpeningMeasure, WidestGap};
use glam::DVec3;
use opencascade::primitives::{Face, PointState, SolidProbe};
use parcad_core::checks::{Check, CheckKind};
use parcad_core::graph::Doc;
use std::collections::BTreeMap;

/// A part's openings, read body by body as each is measured.
#[derive(Default)]
pub struct Found {
    of_the_part: Vec<OpeningMeasure>,
    /// Of a reference a check holds against a body: read for that alone.
    of_references: Vec<OpeningMeasure>,
    /// Where the part's face numbers begin for each body read.
    first_faces: BTreeMap<String, usize>,
}

impl Found {
    pub fn read(&mut self, body: &Body, reference: bool, faces: &[FaceSummary], first_face: usize, doc: &Doc) {
        if reference && !body.name.is_some_and(|name| pairs_held(doc).iter().any(|pair| pair.iter().any(|held| held == name))) {
            return;
        }
        let list = if reference { &mut self.of_references } else { &mut self.of_the_part };
        list.extend(openings(body, faces, first_face));
        self.first_faces.extend(body.name.map(|name| (name.to_owned(), first_face)));
    }

    /// The part's own openings with what stands in each, and the widest gap
    /// round each body a check holds in a hole of another.
    pub fn with_what_stands_in(self, bodies: &[Body], doc: &Doc) -> (Vec<OpeningMeasure>, Vec<LoosestGap>) {
        let of_the_part = self.of_the_part.len();
        let mut every = self.of_the_part;
        every.extend(self.of_references);
        note_what_stands_in(&mut every, bodies, doc);
        let gaps = loosest_gaps(&mut every, bodies, &self.first_faces, doc);
        every.truncate(of_the_part);
        (every, gaps)
    }
}

/// Notes in each opening the bodies standing in it that one of the part's
/// checks names with the opening's own: a body whose fit there is measured is
/// what the opening is for.
fn note_what_stands_in(openings: &mut [OpeningMeasure], bodies: &[Body], doc: &Doc) {
    if openings.is_empty() || doc.checks.is_empty() {
        return;
    }
    let linkage = doc.mechanism.as_ref().and_then(|mechanism| mechanism.resolve().ok());
    let names: Vec<&str> = bodies.iter().filter_map(|b| b.name).collect();
    let boxed: Vec<_> = bodies.iter().filter_map(|b| Some((b.name?, b.shape, b.shape.bounds_enclosing()?))).collect();
    // Loading a body of free-form faces costs far more than a point asked of it.
    let mut loaded: BTreeMap<&str, SolidProbe> = BTreeMap::new();
    for own in &names {
        let mut of_own = openings.iter_mut().filter(|o| o.body.as_deref() == Some(*own)).peekable();
        if of_own.peek().is_none() {
            continue;
        }
        let named_with = |other: &str| other != *own && doc.checks.iter().any(|check| check.reads_pair(own, other, &names, linkage.as_ref(), &doc.checks));
        let partners: Vec<_> = boxed.iter().filter(|(name, ..)| named_with(name)).collect();
        for opening in of_own {
            let points = where_it_would_stand(opening);
            for (name, shape, (lo, hi)) in &partners {
                let near: Vec<DVec3> = points.iter().copied().filter(|p| p.cmpge(*lo).all() && p.cmple(*hi).all()).collect();
                if near.is_empty() {
                    continue;
                }
                let probe = loaded.entry(*name).or_insert_with(|| shape.solid_probe());
                // One at a time: the centre settles most, and on a threaded body each costs 20 ms.
                if near.iter().any(|p| probe.classify_points(std::slice::from_ref(p), CLASSIFY_MM).contains(&PointState::Inside)) {
                    opening.holds.push(name.to_string());
                }
            }
        }
    }
}

/// The pairs a check holds at one pose, whose widest gap is measured.
fn pairs_held(doc: &Doc) -> Vec<&[String; 2]> {
    let held = |check: &&Check| matches!(check.kind(), Ok(CheckKind::Clear | CheckKind::Touching));
    let mut pairs: Vec<&[String; 2]> = doc.checks.iter().filter(held).filter_map(Check::pair).collect();
    pairs.sort();
    pairs.dedup();
    pairs
}

/// The widest gap round each body in a hole of another, the hole's opening
/// noting the body too: a lid's lip is hollow where [`note_what_stands_in`] looks.
fn loosest_gaps(openings: &mut [OpeningMeasure], bodies: &[Body], first_faces: &BTreeMap<String, usize>, doc: &Doc) -> Vec<LoosestGap> {
    let mut gaps = Vec::new();
    let mut axes = 0;
    for (hole, held) in pairs_held(doc).iter().flat_map(|[a, b]| [(a, b), (b, a)]) {
        let one = |name: &str| bodies.iter().position(|b| b.name == Some(name));
        let (Some(of), Some(inside), Some(&first_face)) = (one(hole), one(held), first_faces.get(hole)) else { continue };
        let numbered = |i: usize| (i, bodies[i].shape);
        let own: Vec<usize> = (0..openings.len()).filter(|&i| openings[i].body.as_ref() == Some(hole)).collect();
        let others: Vec<usize> = (0..bodies.len()).filter(|i| ![of, inside].contains(i)).collect();
        let faces: Vec<Face> = bodies[of].shape.faces().collect();
        let lines: Vec<InLine> = InLine::of(openings, &own).into_iter().filter_map(|line| line.reached_by(bodies[inside].shape)).collect();
        let mut sheets = Sheets::over(&lines);
        let mut numbers: Vec<u32> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let number = (0..i).find(|&j| lines[j].is_in_line_with(line)).map_or(axes + i as u32, |j| numbers[j]);
            numbers.push(number);
            let Some(sheets) = sheets.iter_mut().find(|sheets| sheets.takes(line)) else { continue };
            let walls: Vec<u32> = line.openings().flat_map(|i| openings[i].faces.iter().copied()).collect();
            let wall_faces: Vec<Face> = walls.iter().filter_map(|&face| faces.get(face as usize - first_face).cloned()).collect();
            let near: Vec<_> = others.iter().map(|i| numbered(*i)).filter(|(_, other)| line.has_in_reach(other)).collect();
            let widest = match line.loosest(sheets, wall_faces, numbered(inside), &near) {
                Ok(None) => continue,
                Ok(Some(widest)) => Some(WidestGap { mm: widest.mm, at_mm: widest.at.map(|p| p.to_array()), fills: widest.fills }),
                Err(Uncut) => None,
            };
            for i in line.openings() {
                if !openings[i].holds.contains(held) {
                    openings[i].holds.push(held.clone());
                }
            }
            gaps.push(LoosestGap {
                hole: hole.clone(),
                body: held.clone(),
                on_axis: number,
                walls,
                widest,
            });
        }
        axes += lines.len() as u32;
    }
    gaps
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
