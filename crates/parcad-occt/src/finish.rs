//! Where a body's edge finish is not carried through: docs/PERCEPTION.md §28.
//!
//! Two readings of one finished body, each of a corner: the place two faces
//! meet, sharp as an edge or blended as the face that stands in for one.
//!
//! - A sharp sibling: corners that are alike, all but one or two wearing the
//!   same treatment and the rest sharp.
//! - A blend that ends: a blend along a face's outline that stops where the
//!   outline goes on without a corner, sharp.
//!
//! Everything is read off the B-rep and its history. A blend is a face a
//! fillet or chamfer made ([`Body::made_by`]), or a cylinder tangent to the
//! two flats it joins; tangency and which way a corner turns are the
//! selectors' own ([`backend::selectable_edges`]). Nothing here says a part
//! is unfinished: an accent is a sharp sibling too, and only its author knows.

use crate::backend::{self, EdgeCurveKind, SelectableEdge};
use crate::perceive::Body;
use crate::protocol::{EdgeFinish, FaceSummary, Uneven, UnevenFinish};
use glam::DVec3;
use opencascade::primitives::{Face, Shape};
use parcad_core::graph::{Doc, FilletContinuity, Op};
use parcad_core::selectors::Dihedral;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Two lengths or radii are the same within this share of the larger, plus
/// [`SAME_MM`]: an arc's length is summed over chords 0.1 rad apart, 0.04 %
/// short of the curve.
const SAME_SHARE: f64 = 1e-3;
const SAME_MM: f64 = 1e-3;
/// Two corners turn through the same angle within this, degrees.
const SAME_ANGLE_DEG: f64 = 0.5;
/// Two supports that turn less than this from parallel have no corner between them.
const NO_CORNER_DEG: f64 = 1.0;
/// Two points are one vertex within this, mm.
const MEET_MM: f64 = 1e-4;
/// An edge that runs within this of another body along its whole length is
/// a seam between the two, mm: the keys of the controller this was measured
/// on stand 0.6 mm apart and 1.0 mm from the hood over them.
const SEAM_GAP_MM: f64 = 1.0;
/// How many points of an edge are measured against another body.
const SEAM_SAMPLES: usize = 5;

#[derive(Clone, PartialEq)]
struct Treatment {
    name: &'static str,
    amount: f64,
    /// A chamfer's unequal legs as its script writes them; two chamfers are one finish when these agree too.
    unequal: Option<String>,
}

/// A face that stands where its two supports would have met.
struct Strip {
    face: usize,
    supports: [usize; 2],
    /// The edges it shares with each support.
    rails: [Vec<usize>; 2],
    treatment: Treatment,
    convex: bool,
    angle_deg: f64,
}

/// Where two faces meet: one sharp edge, or one strip.
struct Corner {
    supports: [usize; 2],
    treatment: Option<Treatment>,
    curve: EdgeCurveKind,
    closed: bool,
    /// Its length and, for a circle, radius: one for a sharp edge, one per
    /// rail for a strip, whose rail on a cylinder is the edge it replaced.
    runs: Vec<(f64, f64)>,
    convex: bool,
    angle_deg: f64,
    at: DVec3,
    /// The edge a sharp corner is.
    edge: Option<usize>,
}

struct Solid<'a> {
    body: &'a Body<'a>,
    doc: &'a Doc,
    edges: Vec<SelectableEdge>,
    /// Each face's edges that lie between two faces.
    of_face: Vec<Vec<usize>>,
    /// The nodes that first made each face.
    makers: Vec<Vec<u32>>,
    summaries: &'a [FaceSummary],
    faces: Vec<Face>,
    /// The faces each face meets tangent along some edge.
    tangent: Vec<BTreeSet<usize>>,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_SHARE * a.abs().max(b.abs()) + SAME_MM
}

impl<'a> Solid<'a> {
    fn of(body: &'a Body<'a>, summaries: &'a [FaceSummary], logical: &[backend::LogicalEdge], doc: &'a Doc) -> Option<Self> {
        let faces: Vec<Face> = body.shape.faces().collect();
        if summaries.len() != faces.len() || body.made_by.len() != faces.len() {
            return None;
        }
        let (mut edges, splits) = backend::edges_shown_and_split_of(body.shape, true, logical).ok()?;
        edges.extend(splits);
        let mut of_face = vec![Vec::new(); faces.len()];
        let mut tangent = vec![BTreeSet::new(); faces.len()];
        for (index, edge) in edges.iter().enumerate() {
            let Some([a, b]) = between(edge) else { continue };
            of_face[a].push(index);
            of_face[b].push(index);
            if edge.dihedral == Some(Dihedral::Smooth) {
                tangent[a].insert(b);
                tangent[b].insert(a);
            }
        }
        let makers = body
            .made_by
            .iter()
            .map(|chains| {
                let mut first: Vec<u32> = chains.iter().filter_map(|chain| chain.first().copied()).collect();
                first.sort_unstable();
                first.dedup();
                first
            })
            .collect();
        Some(Self { body, doc, edges, of_face, makers, summaries, faces, tangent })
    }

    fn other(&self, edge: usize, face: usize) -> usize {
        let [a, b] = between(&self.edges[edge]).expect("an edge of `of_face` lies between two faces");
        if a == face { b } else { a }
    }

    fn sharp(&self, edge: usize) -> Option<bool> {
        match self.edges[edge].dihedral? {
            Dihedral::Convex => Some(true),
            Dihedral::Concave => Some(false),
            Dihedral::Smooth => None,
        }
    }

    /// The fillet or chamfer that made `face`, when one node alone did.
    fn made_as(&self, face: usize) -> Option<(u32, Treatment)> {
        let [node] = self.makers[face].as_slice() else { return None };
        let treatment = match &self.doc.nodes.get(*node as usize)?.op {
            Op::Fillet { radius, recipe, .. } => Treatment {
                name: match recipe.continuity {
                    FilletContinuity::Tangent => "fillet",
                    FilletContinuity::Curvature => "smooth",
                },
                amount: *radius,
                unequal: None,
            },
            Op::Chamfer { distance, unequal, .. } => Treatment {
                name: "chamfer",
                amount: *distance,
                unequal: unequal.as_ref().map(|legs| legs.written()),
            },
            _ => return None,
        };
        Some((*node, treatment))
    }

    /// `face`'s edges that pass `rail`, by the face across each.
    fn across(&self, face: usize, rail: impl Fn(usize, usize) -> bool) -> BTreeMap<usize, Vec<usize>> {
        let mut by_face: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &edge in &self.of_face[face] {
            let other = self.other(edge, face);
            if rail(edge, other) {
                by_face.entry(other).or_default().push(edge);
            }
        }
        by_face
    }

    /// The outward normal of `face` on `edge`, where the selectors measured it.
    fn normal_on(&self, edge: usize, face: usize) -> Option<(DVec3, DVec3, DVec3)> {
        let side = self.edges[edge].adjacent_faces.iter().find(|side| side.face == face)?;
        Some((side.normal, side.along, side.at))
    }

    /// The sample of `rail` nearest `point`.
    fn nearest_on(&self, rail: &[usize], point: DVec3) -> Option<DVec3> {
        rail.iter()
            .flat_map(|&edge| self.edges[edge].edges.iter())
            .flat_map(|piece| piece.approximation_segments())
            .min_by(|a, b| a.distance_squared(point).total_cmp(&b.distance_squared(point)))
    }

    /// `face` as a blend between two of its neighbours, if it is one.
    fn strip(&self, face: usize) -> Option<Strip> {
        let (rails, treatment) = match self.made_as(face) {
            Some((node, treatment)) => {
                let outside = |other: usize| !self.makers[other].contains(&node);
                if treatment.name == "chamfer" {
                    let sides = self.across(face, |edge, other| outside(other) && self.edges[edge].dihedral.is_some());
                    (self.chamfer_rails(face, sides)?, treatment)
                } else {
                    let sides = self.across(face, |edge, other| outside(other) && self.edges[edge].dihedral == Some(Dihedral::Smooth));
                    (two(sides)?, treatment)
                }
            }
            None => {
                // A cylinder tangent to two flats along its own straight lines.
                let surface = &self.summaries[face].surface;
                if surface.kind != "cylinder" {
                    return None;
                }
                let axis = DVec3::from_array(surface.direction?);
                let sides = self.across(face, |edge, other| {
                    let edge = &self.edges[edge];
                    edge.dihedral == Some(Dihedral::Smooth)
                        && edge.direction.is_some_and(|d| d.dot(axis).abs() > 1.0 - 1e-9)
                        && self.summaries[other].surface.kind == "plane"
                });
                (two(sides)?, Treatment { name: "round", amount: surface.radius?, unequal: None })
            }
        };
        let [(first, first_rail), (second, second_rail)] = rails;
        let (n1, along, at) = self.normal_on(first_rail[0], first)?;
        let n2 = self.faces[second].normal_at(self.nearest_on(&second_rail, at)?).try_normalize()?;
        let angle_deg = n1.dot(n2).clamp(-1.0, 1.0).acos().to_degrees();
        if !(NO_CORNER_DEG..=180.0 - NO_CORNER_DEG).contains(&angle_deg) {
            return None;
        }
        Some(Strip {
            face,
            supports: [first, second],
            rails: [first_rail, second_rail],
            treatment,
            // As `SelectableEdge::classify`: stepping into the first support lands behind the second.
            convex: n1.cross(along).dot(n2) < 0.0,
            angle_deg,
        })
    }

    /// The two neighbours a chamfer's face cuts the corner between: the one
    /// pair whose normals its own lies between. Its ends meet other faces
    /// sharp too, and their normals do not span it.
    fn chamfer_rails(&self, face: usize, sides: BTreeMap<usize, Vec<usize>>) -> Option<[(usize, Vec<usize>); 2]> {
        let sides: Vec<(usize, Vec<usize>)> = sides.into_iter().collect();
        let mut found = None;
        for (i, (first, first_rail)) in sides.iter().enumerate() {
            let (n1, _, at) = self.normal_on(first_rail[0], *first)?;
            let (own, _, _) = self.normal_on(first_rail[0], face)?;
            for (second, second_rail) in &sides[i + 1..] {
                let Some(n2) = self.nearest_on(second_rail, at).and_then(|p| self.faces[*second].normal_at(p).try_normalize()) else {
                    continue;
                };
                let cos = n1.dot(n2);
                let across = n1.cross(n2);
                if across.length() < NO_CORNER_DEG.to_radians().sin() || own.dot(across).abs() > 0.02 * across.length() {
                    continue;
                }
                let share_first = (own.dot(n1) - cos * own.dot(n2)) / (1.0 - cos * cos);
                let share_second = (own.dot(n2) - cos * own.dot(n1)) / (1.0 - cos * cos);
                if share_first > 0.05 && share_second > 0.05 {
                    if found.is_some() {
                        return None;
                    }
                    found = Some([(*first, first_rail.clone()), (*second, second_rail.clone())]);
                }
            }
        }
        found
    }

    fn run_of(&self, rail: &[usize]) -> (f64, f64) {
        let length = rail.iter().map(|&edge| self.length(edge)).sum();
        let radius = self.edges[rail[0]].circle.map_or(0.0, |circle| circle.radius);
        (length, radius)
    }

    /// A closed circle's own length; anything else as sampled.
    fn length(&self, edge: usize) -> f64 {
        let edge = &self.edges[edge];
        match edge.circle {
            Some(circle) if circle.closed && edge.curve == EdgeCurveKind::Circle => std::f64::consts::TAU * circle.radius,
            _ => edge.length,
        }
    }

    fn curve_of(&self, rail: &[usize]) -> (EdgeCurveKind, bool) {
        let first = &self.edges[rail[0]];
        let one_kind = rail.iter().all(|&edge| self.edges[edge].curve == first.curve);
        let closed = rail.len() == 1 && first.circle.is_some_and(|circle| circle.closed);
        (if one_kind { first.curve } else { EdgeCurveKind::Other }, closed)
    }

    fn tags_between(&self, supports: [usize; 2]) -> Option<[String; 2]> {
        let tag = |face: usize| self.body.face_tags.get(face)?.first().cloned();
        Some([tag(supports[0])?, tag(supports[1])?])
    }
}

/// The two faces an edge lies between, when it lies between two.
fn between(edge: &SelectableEdge) -> Option<[usize; 2]> {
    match edge.adjacent_faces.as_slice() {
        [a, b] if a.face != b.face => Some([a.face, b.face]),
        _ => None,
    }
}

fn two(sides: BTreeMap<usize, Vec<usize>>) -> Option<[(usize, Vec<usize>); 2]> {
    let sides: Vec<(usize, Vec<usize>)> = sides.into_iter().collect();
    <[(usize, Vec<usize>); 2]>::try_from(sides).ok()
}

fn curve_name(curve: EdgeCurveKind, closed: bool) -> &'static str {
    match curve {
        EdgeCurveKind::Line => "line",
        EdgeCurveKind::Circle if closed => "circle",
        EdgeCurveKind::Circle => "arc",
        EdgeCurveKind::Other => "curve",
    }
}

/// Which edges run along another body: each asked once.
struct Seams<'a> {
    others: &'a [&'a Shape],
    boxes: Vec<Option<Option<(DVec3, DVec3)>>>,
    known: BTreeMap<usize, bool>,
}

impl<'a> Seams<'a> {
    fn new(others: &'a [&'a Shape]) -> Self {
        Self { others, boxes: vec![None; others.len()], known: BTreeMap::new() }
    }

    /// Whether every sampled point of `edge` is within [`SEAM_GAP_MM`] of one other body.
    fn seam(&mut self, solid: &Solid, edge: usize) -> bool {
        if let Some(known) = self.known.get(&edge) {
            return *known;
        }
        let points: Vec<DVec3> = solid.edges[edge].edges.iter().flat_map(|piece| piece.approximation_segments()).collect();
        let samples: Vec<DVec3> = match points.as_slice() {
            [] => Vec::new(),
            [a, b] => (1..=SEAM_SAMPLES).map(|k| a.lerp(*b, k as f64 / (SEAM_SAMPLES + 1) as f64)).collect(),
            many => (1..=SEAM_SAMPLES).map(|k| many[k * (many.len() - 1) / (SEAM_SAMPLES + 1)]).collect(),
        };
        let mut found = false;
        for (index, other) in self.others.iter().enumerate() {
            let bounds = *self.boxes[index].get_or_insert_with(|| other.bounds_enclosing());
            let near_box = |p: &DVec3| {
                bounds.is_none_or(|(low, high)| p.cmpge(low - SEAM_GAP_MM).all() && p.cmple(high + SEAM_GAP_MM).all())
            };
            if samples.is_empty() || !samples.iter().all(near_box) {
                continue;
            }
            let near = |p: &DVec3| other.distance_to_point(*p).is_some_and(|(distance, _)| distance <= SEAM_GAP_MM + SAME_MM);
            if samples.iter().all(near) {
                found = true;
                break;
            }
        }
        self.known.insert(edge, found);
        found
    }
}

/// One body's corners: where its finish is not carried through, and how
/// many are finished at all.
#[derive(Default)]
pub struct Census {
    pub uneven: Vec<UnevenFinish>,
    pub finish: EdgeFinish,
}

/// One body's corners by finish. `others` are the part's other bodies, which
/// decide what is a seam.
pub fn census(body: &Body, summaries: &[FaceSummary], logical: &[backend::LogicalEdge], doc: &Doc, others: &[&Shape]) -> Census {
    let Some(solid) = Solid::of(body, summaries, logical, doc) else { return Census::default() };
    let strips: Vec<Strip> = (0..solid.faces.len()).filter_map(|face| solid.strip(face)).collect();

    // An edge is a sharp corner unless a treatment owns it: a rail, the end
    // of a strip, or the patch where three fillets meet.
    let mut treated: Vec<bool> = (0..solid.faces.len()).map(|face| solid.made_as(face).is_some()).collect();
    for strip in &strips {
        treated[strip.face] = true;
    }
    let sharp: Vec<Option<bool>> = (0..solid.edges.len())
        .map(|edge| {
            let [a, b] = between(&solid.edges[edge])?;
            if treated[a] || treated[b] {
                return None;
            }
            solid.sharp(edge)
        })
        .collect();

    let mut corners: Vec<Corner> = Vec::new();
    for strip in &strips {
        let (curve, closed) = solid.curve_of(&strip.rails[0]);
        if solid.curve_of(&strip.rails[1]).0 != curve {
            continue;
        }
        let middle = |rail: &[usize]| solid.edges[rail[0]].centre;
        corners.push(Corner {
            supports: strip.supports,
            treatment: Some(strip.treatment.clone()),
            curve,
            closed,
            runs: strip.rails.iter().map(|rail| solid.run_of(rail)).collect(),
            convex: strip.convex,
            angle_deg: strip.angle_deg,
            at: (middle(&strip.rails[0]) + middle(&strip.rails[1])) / 2.0,
            edge: None,
        });
    }
    for (edge, convex) in sharp.iter().enumerate() {
        let Some(convex) = *convex else { continue };
        let (curve, closed) = solid.curve_of(&[edge]);
        corners.push(Corner {
            supports: between(&solid.edges[edge]).expect("a sharp corner lies between two faces"),
            treatment: None,
            curve,
            closed,
            runs: vec![solid.run_of(&[edge])],
            convex,
            angle_deg: solid.edges[edge].angle_deg,
            at: solid.edges[edge].centre,
            edge: Some(edge),
        });
    }

    let finish = EdgeFinish {
        sharp_outside: sharp.iter().filter(|convex| **convex == Some(true)).count(),
        finished: treated.iter().filter(|treated| **treated).count(),
    };
    let mut seams = Seams::new(others);
    let mut uneven = sharp_siblings(&solid, &corners, &mut seams);
    uneven.extend(blends_that_end(&solid, &strips, &treated, &mut seams));
    Census { uneven, finish }
}

/// Corners alike in what made their faces, their curve, their length and
/// their turn, where all but one or two wear one treatment.
fn sharp_siblings(solid: &Solid, corners: &[Corner], seams: &mut Seams) -> Vec<UnevenFinish> {
    type MadeBy<'m> = (&'m [u32], &'m [u32]);
    let made_by = |corner: &Corner| -> MadeBy {
        let [a, b] = corner.supports.map(|face| solid.makers[face].as_slice());
        if a <= b { (a, b) } else { (b, a) }
    };
    let mut buckets: BTreeMap<(MadeBy, EdgeCurveKind, bool), Vec<usize>> = BTreeMap::new();
    for (index, corner) in corners.iter().enumerate() {
        buckets.entry((made_by(corner), corner.curve, corner.convex)).or_default().push(index);
    }
    let alike = |a: &Corner, b: &Corner| {
        (a.angle_deg - b.angle_deg).abs() <= SAME_ANGLE_DEG
            && a.runs.iter().any(|&(la, ra)| b.runs.iter().any(|&(lb, rb)| same(la, lb) && same(ra, rb)))
    };

    let mut found = Vec::new();
    for members in buckets.values().filter(|members| members.len() >= 3) {
        // Each corner joins the first group it is like one member of.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &index in members {
            let like: Vec<usize> = (0..groups.len())
                .filter(|&g| groups[g].iter().any(|&other| alike(&corners[index], &corners[other])))
                .collect();
            match like.as_slice() {
                [] => groups.push(vec![index]),
                [first, rest @ ..] => {
                    groups[*first].push(index);
                    for &g in rest.iter().rev() {
                        let merged = groups.remove(g);
                        groups[*first].extend(merged);
                    }
                }
            }
        }
        for group in groups {
            // The whole group, and failing that its corners on one face: the
            // rims of a row of holes on the side they were broken, where the
            // far rims of the same holes are alike and sharp.
            let faces: BTreeSet<usize> = group.iter().flat_map(|&i| corners[i].supports).collect();
            let on_one_face = faces.into_iter().map(|face| group.iter().copied().filter(|&i| corners[i].supports.contains(&face)).collect());
            let mut told: Vec<Vec<[f64; 3]>> = Vec::new();
            for (nth, set) in std::iter::once(group.clone()).chain(on_one_face).enumerate() {
                let Some(finding) = outlier(solid, corners, &set, seams) else { continue };
                let Uneven::SharpSibling { sharp_at, .. } = &finding.found else { continue };
                if !told.contains(sharp_at) {
                    told.push(sharp_at.clone());
                    found.push(finding);
                }
                if nth == 0 {
                    break;
                }
            }
        }
    }
    found
}

/// `set` as a finding, when all but one or two of its corners wear one treatment.
fn outlier(solid: &Solid, corners: &[Corner], set: &[usize], seams: &mut Seams) -> Option<UnevenFinish> {
    let treated: Vec<&Corner> = set.iter().map(|&i| &corners[i]).filter(|c| c.treatment.is_some()).collect();
    let sharp: Vec<&Corner> = set.iter().map(|&i| &corners[i]).filter(|c| c.treatment.is_none()).collect();
    let treatment = treated.first()?.treatment.clone()?;
    let one_treatment = treated.iter().all(|c| c.treatment.as_ref() == Some(&treatment));
    if !one_treatment || sharp.is_empty() || sharp.len() > 2 || treated.len() < 2 * sharp.len() {
        return None;
    }
    let outside: Vec<&Corner> = sharp.into_iter().filter(|c| !c.edge.is_some_and(|edge| seams.seam(solid, edge))).collect();
    let first = outside.first()?;
    let mut sharp_at: Vec<[f64; 3]> = outside.iter().map(|c| c.at.to_array()).collect();
    sharp_at.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Some(UnevenFinish {
        body: solid.body.name.map(str::to_owned),
        treatment: treatment.name.to_owned(),
        amount_mm: treatment.amount,
        unequal: treatment.unequal.clone(),
        found: Uneven::SharpSibling {
            alike: treated.len() + outside.len(),
            treated: treated.len(),
            curve: curve_name(first.curve, first.closed).to_owned(),
            length_mm: first.runs[0].0,
            convex: first.convex,
            angle_deg: first.angle_deg,
            between: solid.tags_between(first.supports),
            sharp_at,
        },
    })
}

/// Strips whose rail on a support stops at a vertex from which that
/// support's outline goes on sharp against the strip's other support, or
/// against a face that continues it tangent: the two met along one line
/// with no corner in it, and the blend covers only part of that line.
fn blends_that_end(solid: &Solid, strips: &[Strip], treated: &[bool], seams: &mut Seams) -> Vec<UnevenFinish> {
    let meets = |a: DVec3, b: DVec3| a.distance(b) <= MEET_MM;
    let continues = |beside: usize, next: usize| beside == next || solid.tangent[beside].contains(&next);
    let mut found = Vec::new();
    for strip in strips {
        let width = solid.edges[strip.rails[0][0]].centre.distance(solid.edges[strip.rails[1][0]].centre);
        let mut ends: Vec<(DVec3, f64, usize)> = Vec::new();
        let around: HashSet<usize> = solid.of_face[strip.face].iter().map(|&edge| solid.other(edge, strip.face)).collect();
        for side in 0..2 {
            let (outline, beside) = (strip.supports[side], strip.supports[1 - side]);
            let rail = &strip.rails[side];
            // What continues `beside` past the strip's end: itself, and the faces
            // tangent to it one after another among those the strip runs into.
            // Not through another blend: a fillet beside this one turns the
            // corner the outline has, and a box's upright is no continuation.
            let mut onward = HashSet::from([beside]);
            let mut reached = vec![beside];
            while let Some(face) = reached.pop() {
                for &next in &solid.tangent[face] {
                    if onward.insert(next) && around.contains(&next) && !treated[next] {
                        reached.push(next);
                    }
                }
            }
            let rail_ends: Vec<DVec3> = rail.iter().flat_map(|&edge| solid.edges[edge].ends).collect();
            for &vertex in &rail_ends {
                if rail_ends.iter().filter(|other| meets(vertex, **other)).count() != 1 {
                    continue;
                }
                // Along the support's outline from the vertex, while each next
                // edge is sharp the same way and its far face continues the last.
                let (mut at, mut beside, mut walked) = (vertex, beside, Vec::new());
                let mut length = 0.0;
                while let Some(&next) = solid.of_face[outline].iter().find(|&&edge| {
                    let far = solid.other(edge, outline);
                    // The end of another blend counts: a corner round's rim is sharp too.
                    solid.sharp(edge) == Some(strip.convex)
                        && !walked.contains(&edge)
                        && solid.edges[edge].ends.iter().any(|end| meets(*end, at))
                        && if walked.is_empty() { onward.contains(&far) } else { continues(beside, far) }
                }) {
                    if seams.seam(solid, next) {
                        break;
                    }
                    let [a, b] = solid.edges[next].ends;
                    walked.push(next);
                    length += solid.length(next);
                    beside = solid.other(next, outline);
                    if meets(a, b) {
                        break;
                    }
                    at = if meets(a, at) { b } else { a };
                }
                if walked.is_empty() {
                    continue;
                }
                // Both rails of one end can find the same run; the longer is kept.
                match ends.iter_mut().find(|(seen, ..)| seen.distance(vertex) <= 1.5 * width + MEET_MM) {
                    Some(seen) if seen.1 < length => *seen = (vertex, length, walked.len()),
                    Some(_) => {}
                    None => ends.push((vertex, length, walked.len())),
                }
            }
        }
        let [first, second] = &strip.rails;
        for (ends_at, sharp_mm, pieces) in ends {
            found.push(UnevenFinish {
                body: solid.body.name.map(str::to_owned),
                treatment: strip.treatment.name.to_owned(),
                amount_mm: strip.treatment.amount,
                unequal: strip.treatment.unequal.clone(),
                found: Uneven::BlendEnds {
                    // The longer rail: an end cut on a slant shortens one of the two.
                    blend_mm: solid.run_of(first).0.max(solid.run_of(second).0),
                    blend_at: ((solid.edges[first[0]].centre + solid.edges[second[0]].centre) / 2.0).to_array(),
                    ends_at: ends_at.to_array(),
                    sharp_mm,
                    pieces,
                },
            });
        }
    }
    found
}
