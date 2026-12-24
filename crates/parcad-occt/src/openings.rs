//! Every opening of a finished body, holes and pockets of any section, and
//! what each measures: docs/PERCEPTION.md §49.
//!
//! An opening is what a face is missing: a loop of edges inside a face whose
//! far side turns into the material. The faces past that loop, up to the next
//! such loop, are its walls, so a counterbore is a blind opening above a
//! through one, as `HoleMeasure` reads it. Where the mouth runs over several
//! faces no one face misses it, and `rings` finds the walls that close round.
//! `section` reads what a caliper does across the walls that run along it, the
//! least width and the width square to that one, and the bar that goes in.
//! Nothing here knows what the opening was meant to be.

mod bulges;
mod rings;
mod section;

use crate::perceive::Body;
use crate::protocol::{FaceSummary, OpeningMeasure};
use glam::{DVec2, DVec3};
use opencascade::inspect::{EdgeAdjacentFace, EdgeFaceMap, SurfaceType};
use opencascade::primitives::{Edge, Face, PointState, SolidProbe};
use parcad_core::graph::Doc;
use bulges::{clear_of, Bulging, BULGE_MM};
use section::{calipers, circle_through, ribbed_round, round_section, to_segment, widest_bar, within, Hull, Segment, CHORD_MM, RIM_MM, ROUND_MM};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::f64::consts::{PI, TAU};

/// A wall runs along the opening within this sine.
const ALONG: f64 = 1e-3;
/// An opening may lean this far from square to its mouth, as a cosine.
const STEEPEST_LEAN: f64 = 0.3;
/// Walls that leave half the way round open, less this in radians, do not close.
const LEAST_TURN: f64 = 0.02;
/// A pocket's floor leans at most this far from square to it, as a cosine: a boss's flank is steeper.
const FLOOR_LEAN: f64 = 0.7;
/// Two faces that meet flatter than this turn no corner.
const SMOOTH_COS: f64 = 0.999_847_7;
/// Two edges end at one point within this.
const SAME_POINT_MM: f64 = 1e-5;
/// How far past an opening's end it is tested for material, mm, and how far
/// out toward its wall, as a share of the bar's radius: `perceive`'s own.
const END_STEP_MM: f64 = 0.05;
const END_RADIUS: f64 = 0.99;
const CLASSIFY_MM: f64 = 1e-6;
/// How far out from the middle of an opening a body standing in it is looked
/// for, as a share of the bar that goes in: a bushing has no middle.
const HELD_AT: f64 = 0.85;

/// One loop of edges missing from a face, or from several that meet round it,
/// whose far side goes into the body.
struct Mouth {
    /// The face the loop is in, or the first of those it runs over.
    host: usize,
    /// The host's outward normal at the loop.
    out: DVec3,
    edges: Vec<usize>,
    /// The faces past the loop, along it.
    walls: BTreeSet<usize>,
}

struct Skin<'a> {
    faces: &'a [Face],
    summaries: &'a [FaceSummary],
    map: EdgeFaceMap,
    of_face: Vec<Vec<usize>>,
    of_edge: Vec<Vec<usize>>,
    /// Each edge's points once asked for: a rim is read by every wall it bounds.
    sampled: Vec<OnceCell<Vec<DVec3>>>,
    straight: Vec<OnceCell<Option<DVec3>>>,
    /// Each edge's faces, found by an integral along it.
    beside: Vec<OnceCell<Vec<EdgeAdjacentFace>>>,
}

impl<'a> Skin<'a> {
    fn of(body: &Body, faces: &'a [Face], summaries: &'a [FaceSummary]) -> Self {
        let map = body.shape.edge_face_map();
        let mut of_edge = vec![Vec::new(); map.edge_count()];
        let of_face: Vec<Vec<usize>> = faces
            .iter()
            .enumerate()
            .map(|(f, face)| {
                let mut own: Vec<usize> = face.edges().filter_map(|edge| map.edge_index(&edge)).collect();
                own.sort_unstable();
                own.dedup();
                own.iter().for_each(|&e| of_edge[e].push(f));
                own
            })
            .collect();
        let sampled = vec![OnceCell::new(); map.edge_count()];
        let straight = vec![OnceCell::new(); map.edge_count()];
        let beside = vec![OnceCell::new(); map.edge_count()];
        Self { faces, summaries, map, of_face, of_edge, sampled, straight, beside }
    }

    fn beside(&self, edge: usize) -> &[EdgeAdjacentFace] {
        self.beside[edge].get_or_init(|| self.map.adjacent_faces_at(edge))
    }

    fn other(&self, edge: usize, face: usize) -> Option<usize> {
        self.of_edge[edge].iter().copied().find(|&f| f != face)
    }

    /// The loops of edges missing from inside `face`.
    fn inner_loops(&self, face: usize) -> Vec<Vec<usize>> {
        // In order: the openings of one size are listed in the order their loops are found.
        let outer: BTreeSet<usize> = self.faces[face].outer_wire().edges().filter_map(|e| self.map.edge_index(&e)).collect();
        let mut loops = self.joined(self.of_face[face].iter().copied().filter(|e| !outer.contains(e)));
        let (seams, bounds): (Vec<usize>, Vec<usize>) = outer.iter().partition(|&&e| self.of_edge[e].len() == 1);
        if !seams.is_empty() {
            loops.extend(self.across_the_seam(&seams, self.joined(bounds.into_iter())));
        }
        loops
    }

    /// The loops among `bounds` that are holes the seam of a round face runs
    /// into. The outer wire joins them to the face's ends by the seam; put
    /// aside, it met a hole on two sides and an end on one.
    fn across_the_seam(&self, seams: &[usize], bounds: Vec<Vec<usize>>) -> Vec<Vec<usize>> {
        let same = |a: &DVec3, b: &DVec3| a.distance(*b) <= SAME_POINT_MM;
        // A pole's own edge has no length, and says only that the seam ends there.
        let seam_ends: Vec<DVec3> = seams.iter().map(|&e| self.ends(e)).filter(|[a, b]| !same(a, b)).flatten().collect();
        let corners: Vec<Vec<DVec3>> = bounds.iter().map(|run| run.iter().flat_map(|&e| self.ends(e)).collect()).collect();
        let met: Vec<usize> = corners
            .iter()
            .map(|corners| {
                let mut at: Vec<DVec3> = Vec::new();
                for p in corners.iter().filter(|p| seam_ends.iter().any(|q| same(p, q))) {
                    if !at.iter().any(|q| same(p, q)) {
                        at.push(*p);
                    }
                }
                at.len()
            })
            .collect();
        let pole = |p: &DVec3| seam_ends.iter().filter(|q| same(p, q)).count() == 1 && !corners.iter().flatten().any(|q| same(p, q));
        let goes_round = met.contains(&1) || seam_ends.iter().any(pole);
        // A patch the seam happens to cross has a boundary of its own round every hole in it.
        let reach = |run: &[usize]| {
            let mut points = run.iter().flat_map(|&e| self.points(e)).copied();
            let Some(first) = points.next() else { return 0.0 };
            let (lo, hi) = points.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
            lo.distance(hi)
        };
        let boundary = if goes_round { None } else { (0..bounds.len()).max_by(|&a, &b| reach(&bounds[a]).total_cmp(&reach(&bounds[b]))) };
        bounds.into_iter().enumerate().filter(|(i, _)| met[*i] >= 2 && Some(*i) != boundary).map(|(_, run)| run).collect()
    }

    fn ends(&self, edge: usize) -> [DVec3; 2] {
        let edge = self.map.edge(edge);
        [edge.start_point(), edge.end_point()]
    }

    /// `edges` in runs that share their ends.
    fn joined(&self, edges: impl Iterator<Item = usize>) -> Vec<Vec<usize>> {
        let mut left: Vec<(usize, [DVec3; 2])> = edges.map(|e| (e, self.ends(e))).collect();
        let mut runs = Vec::new();
        while let Some((first, ends)) = left.pop() {
            let mut run = vec![first];
            let mut open: Vec<DVec3> = ends.to_vec();
            while let Some(p) = open.pop() {
                let mut i = 0;
                while i < left.len() {
                    if left[i].1.iter().any(|q| q.distance(p) <= SAME_POINT_MM) {
                        let (e, [a, b]) = left.swap_remove(i);
                        run.push(e);
                        open.extend([a, b]);
                    } else {
                        i += 1;
                    }
                }
            }
            runs.push(run);
        }
        runs
    }

    /// The loop as a mouth, or nothing where it is the foot of a boss. Which
    /// of an edge's two faces is the opening's own, `walled` says.
    fn mouth(&self, edges: Vec<usize>, walled: impl Fn(usize) -> bool) -> Option<Mouth> {
        let mut host = None;
        let mut into = 0.0;
        let mut out = DVec3::ZERO;
        let mut walls = BTreeSet::new();
        for &e in &edges {
            let sides = self.beside(e);
            let here = sides.iter().find(|s| !walled(s.face))?;
            let there = sides.iter().find(|s| walled(s.face))?;
            host.get_or_insert(here.face);
            walls.insert(there.face);
            let length = length_of(&self.map.edge(e));
            out += here.normal * length;
            let turns_in = if here.normal.dot(there.normal) >= SMOOTH_COS {
                (DVec3::from(self.summaries[there.face].centroid) - here.at).dot(here.normal) < 0.0
            } else {
                here.normal.cross(here.along).dot(there.normal) < 0.0
            };
            into += if turns_in { length } else { -length };
        }
        (into > 0.0).then_some(Mouth { host: host?, out: out.normalize_or_zero(), edges, walls })
    }

    fn points(&self, edge: usize) -> &[DVec3] {
        self.sampled[edge].get_or_init(|| self.map.edge(edge).approximation_within(CHORD_MM).collect())
    }

    /// `edges` as `flat` sees them, chord by chord.
    fn drawn(&self, edges: impl Iterator<Item = usize>, flat: impl Fn(DVec3) -> DVec2) -> Vec<Segment> {
        edges.flat_map(|e| self.points(e).windows(2).map(|w| [flat(w[0]), flat(w[1])]).collect::<Vec<_>>()).collect()
    }

    /// A straight edge's direction.
    fn straight(&self, edge: usize) -> Option<DVec3> {
        *self.straight[edge].get_or_init(|| self.map.edge(edge).curve_info().filter(|info| info.is_straight).and_then(|info| info.line_direction))
    }

    /// Whether every point of `face` moves along `axis` without leaving its surface.
    fn runs_along(&self, face: usize, axis: DVec3) -> bool {
        let surface = &self.summaries[face].surface;
        let Some(direction) = surface.direction.map(DVec3::from) else { return false };
        match surface.kind.as_str() {
            "plane" => direction.dot(axis).abs() <= ALONG,
            "cylinder" => direction.cross(axis).length() <= ALONG,
            // An extruded curve is a surface with no placement of its own: its straight edges say.
            _ => false,
        }
    }

    fn is_wall_along(&self, face: usize, axis: DVec3) -> bool {
        self.runs_along(face, axis) || self.swept_along(face, axis)
    }

    fn is_free_form(&self, face: usize) -> bool {
        !matches!(self.summaries[face].surface.kind.as_str(), "plane" | "cylinder" | "cone" | "sphere" | "torus")
    }

    /// Whether `face` is a flat across `axis`, one scaled out of its plane's kind too.
    fn is_square_to(&self, face: usize, axis: DVec3) -> bool {
        let surface = &self.summaries[face].surface;
        let across = |n: DVec3| n.cross(axis).length() <= ALONG;
        let rims = || self.of_face[face].iter().flat_map(|&e| self.beside(e)).filter(|side| side.face == face);
        surface.kind == "plane" && surface.direction.is_some_and(|n| across(n.into()))
            || self.is_free_form(face) && rims().all(|side| across(side.normal)) && rims().next().is_some()
    }

    /// Whether a free-form face is a wall along `axis`: one of its edges runs
    /// that way, and it faces square to it at the middle of every edge. A flat
    /// scaled more one way than another is such a face, its rims straight.
    fn swept_along(&self, face: usize, axis: DVec3) -> bool {
        if !self.is_free_form(face) {
            return false;
        }
        let edges = &self.of_face[face];
        let square = |e: usize| self.beside(e).iter().filter(|side| side.face == face).all(|side| side.normal.dot(axis).abs() <= ALONG);
        edges.iter().any(|&e| self.straight(e).is_some_and(|d| d.cross(axis).length() <= ALONG)) && edges.iter().all(|&e| square(e))
    }

    /// The directions of the flats among `walls`, square to `axis`.
    fn flats(&self, walls: &[usize], axis: DVec3) -> Vec<DVec3> {
        let of_wall = |&f: &usize| {
            let surface = &self.summaries[f].surface;
            let normal = surface.direction.filter(|_| surface.kind == "plane").map(DVec3::from);
            let rims = self.of_face[f].iter().filter_map(|&e| self.straight(e)).filter(|d| d.dot(axis).abs() <= ALONG);
            normal.map(|n| axis.cross(n).normalize_or_zero()).into_iter().chain(rims).collect::<Vec<_>>()
        };
        walls.iter().flat_map(of_wall).collect()
    }
}

fn length_of(edge: &Edge) -> f64 {
    edge.curve_info().map_or(0.0, |info| info.length)
}

/// The faces past `mouths`' loops, each set up to the next loop.
fn regions(skin: &Skin, mouths: &[Mouth]) -> Vec<usize> {
    let barrier: HashSet<usize> = mouths.iter().flat_map(|m| m.edges.iter().copied()).collect();
    let mut region = vec![usize::MAX; skin.faces.len()];
    let mut next = 0;
    for start in 0..region.len() {
        if region[start] != usize::MAX {
            continue;
        }
        region[start] = next;
        let mut queue = VecDeque::from([start]);
        while let Some(f) = queue.pop_front() {
            for &e in skin.of_face[f].iter().filter(|e| !barrier.contains(e)) {
                if let Some(g) = skin.other(e, f).filter(|&g| region[g] == usize::MAX) {
                    region[g] = next;
                    queue.push_back(g);
                }
            }
        }
        next += 1;
    }
    region
}

/// The way the opening past `mouth` runs: the direction most of its walls'
/// area runs along, of those that leave through the mouth.
fn runs(skin: &Skin, mouth: &Mouth, walls: &[usize]) -> DVec3 {
    let mut candidates = Vec::new();
    for &f in walls {
        let surface = &skin.summaries[f].surface;
        if matches!(surface.kind.as_str(), "cylinder" | "cone") {
            candidates.extend(surface.direction.map(DVec3::from));
        }
        for d in skin.of_face[f].iter().filter_map(|&e| skin.straight(e)) {
            if !candidates.iter().any(|known| known.cross(d).length() <= 1e-9) {
                candidates.push(d);
            }
        }
    }
    let mut best = (mouth.out, -1.0);
    // The mouth's own way last: over a curved face it is a sum, a hair off the walls'.
    for d in candidates.into_iter().chain([mouth.out]) {
        if d.dot(mouth.out).abs() < STEEPEST_LEAN {
            continue;
        }
        let along: Vec<usize> = walls.iter().copied().filter(|&f| skin.is_wall_along(f, d)).collect();
        let area: f64 = along.iter().map(|&f| skin.summaries[f].area_mm2).sum();
        // The corner of a drafted pocket runs along two of its walls, and the others lean.
        if d.cross(mouth.out).length() > ALONG && !stand_all_round(skin, &along, d) {
            continue;
        }
        if area > best.1 * (1.0 + 1e-9) {
            best = (d, area);
        }
    }
    if best.0.dot(mouth.out) < 0.0 { -best.0 } else { best.0 }
}

/// Whether `walls`, all along `axis`, face it from every side.
fn stand_all_round(skin: &Skin, walls: &[usize], axis: DVec3) -> bool {
    let (u, v) = axis.any_orthonormal_pair();
    let flat = |p: DVec3| DVec2::new(p.dot(u), p.dot(v));
    // A wall faces square to its rims, to the side it does at the middle of each. Seen along
    // the walls a rim may turn back over itself, and the wall still faces the way it did.
    let facing = |f: usize, e: usize| -> Vec<DVec2> {
        let Some(side) = skin.beside(e).iter().find(|side| side.face == f) else { return Vec::new() };
        let mut rim = skin.drawn(std::iter::once(e), flat);
        rim.retain(|[a, b]| a.distance(*b) > SAME_POINT_MM);
        let at = flat(side.at);
        let Some(middle) = (0..rim.len()).min_by(|&a, &b| to_segment(at, rim[a]).total_cmp(&to_segment(at, rim[b]))) else { return Vec::new() };
        let mut across: Vec<DVec2> = rim.iter().map(|[a, b]| (*b - *a).perp()).collect();
        let toward = |n: DVec2, way: DVec2| if n.dot(way) < 0.0 { -n } else { n };
        across[middle] = toward(across[middle], flat(side.normal));
        for i in (0..middle).rev() {
            across[i] = toward(across[i], across[i + 1]);
        }
        for i in middle + 1..across.len() {
            across[i] = toward(across[i], across[i - 1]);
        }
        across
    };
    let rims = walls.iter().flat_map(|&f| skin.of_face[f].iter().map(move |&e| (f, e)));
    let mut ways: Vec<f64> = rims.flat_map(|(f, e)| facing(f, e)).map(|n| n.y.atan2(n.x)).collect();
    ways.sort_by(f64::total_cmp);
    let turns = ways.iter().zip(ways.iter().skip(1).copied().chain(ways.first().map(|first| first + TAU))).map(|(a, b)| b - a);
    !ways.is_empty() && turns.fold(0.0, f64::max) < PI - LEAST_TURN
}

/// The far end of one opening, and the mouths that may leave it there.
struct Onward<'a> {
    skin: &'a Skin<'a>,
    mouths: &'a [Mouth],
    region: &'a [usize],
    /// The walls' own region, and whether it runs out round the mouth.
    of: usize,
    leaks: bool,
    axis: DVec3,
    /// The far end, along `axis`.
    foot: f64,
}

impl Onward<'_> {
    /// The mouths this opening could leave by, besides its own.
    fn ways_out(&self, mouth: &Mouth) -> Vec<&Mouth> {
        let led_to = |other: &Mouth| self.region[other.host] == self.of || other.walls.iter().any(|&f| self.region[f] == self.of);
        self.mouths.iter().filter(|other| !std::ptr::eq(*other, mouth) && led_to(other)).collect()
    }

    /// Whether the walls close everywhere but at `mouth`.
    fn is_a_pocket(&self, mouth: &Mouth) -> bool {
        !self.leaks && self.ways_out(mouth).is_empty()
    }

    /// Whether a bar standing at a centre, with its radius, leaves past the far
    /// end, read off the topology; nothing where that does not settle it. Asking
    /// the solid about a point costs tens of milliseconds on a part with
    /// free-form faces.
    fn lets_through(&self, mouth: &Mouth, walls: &[usize], flat: impl Fn(DVec3) -> DVec2, (centre, radius): (DVec2, f64)) -> Option<bool> {
        if self.leaks {
            return None;
        }
        let square_on = |f: usize| self.skin.is_square_to(f, self.axis);
        let passes = |other: &Mouth| {
            // One across the bar's way has no outline from here.
            if other.out.dot(self.axis).abs() < STEEPEST_LEAN {
                return false;
            }
            let rim = self.skin.drawn(other.edges.iter().copied(), &flat);
            let room = rim.iter().map(|&s| to_segment(centre, s)).fold(f64::INFINITY, f64::min);
            // A counterbore is blind whatever bar a lip lets reach its pilot; one drill's hole in the far wall is this same hole.
            let in_a_ledge = walls.contains(&other.host) && square_on(other.host);
            within(&rim, centre) && room >= radius * END_RADIUS && (!in_a_ledge || room - radius <= END_STEP_MM)
        };
        if self.ways_out(mouth).into_iter().any(passes) {
            return Some(true);
        }
        let at_the_foot = |f: usize| (DVec3::from(self.skin.summaries[f].centroid).dot(self.axis) - self.foot).abs() <= END_STEP_MM;
        walls.iter().any(|&f| square_on(f) && at_the_foot(f)).then_some(false)
    }
}

/// Every opening of `body`, in the order of the faces their mouths are in.
/// `first_face` is the body's first face in the part's numbering.
pub fn openings(body: &Body, summaries: &[FaceSummary], first_face: usize) -> Vec<OpeningMeasure> {
    let faces: Vec<Face> = body.shape.faces().collect();
    if body.surface || faces.len() != summaries.len() {
        return Vec::new();
    }
    let skin = Skin::of(body, &faces, summaries);
    let mut mouths: Vec<Mouth> = (0..faces.len())
        .flat_map(|f| skin.inner_loops(f).into_iter().map(move |edges| (f, edges)))
        .filter_map(|(f, edges)| skin.mouth(edges, |wall| wall != f))
        .collect();
    mouths.extend(rings::mouths_of_rings(&skin, &mouths));
    if mouths.is_empty() {
        return Vec::new();
    }
    let region = regions(&skin, &mouths);
    // Loading a body of free-form faces costs far more than a point asked of it.
    let probe: RefCell<Option<SolidProbe>> = RefCell::new(None);
    let state_of = |p: DVec3| probe.borrow_mut().get_or_insert_with(|| body.shape.solid_probe()).classify_points(&[p], CLASSIFY_MM)[0];

    // Mouths of one region that run the same way over the same place are two ends of one opening.
    let mut found: Vec<(usize, DVec3, Hull, OpeningMeasure)> = Vec::new();
    for mouth in &mouths {
        let of = region[*mouth.walls.first().expect("a mouth has a wall")];
        let leaks = region[mouth.host] == of;
        // A loop the walls lead round is no boundary of theirs: then only what touches it is its walls.
        let walls: Vec<usize> = if leaks { mouth.walls.iter().copied().collect() } else { (0..faces.len()).filter(|&f| region[f] == of).collect() };
        let axis = runs(&skin, mouth, &walls);
        let (u, v) = axis.any_orthonormal_pair();
        let flat = |p: DVec3| DVec2::new(p.dot(u), p.dot(v));
        let rim: Vec<DVec3> = mouth.edges.iter().flat_map(|&e| skin.points(e)).copied().collect();
        let Some(mouth_hull) = Hull::of(rim.iter().copied().map(flat)) else { continue };
        let near = |p: DVec2| mouth_hull.past(p) <= RIM_MM;

        let edges_of = |set: &[usize]| set.iter().flat_map(|&f| skin.of_face[f].iter().copied()).collect::<BTreeSet<usize>>();
        // A wall counts where the mouth can see it: a wider cavity below is another size.
        let seen = |set: &[usize]| edges_of(set).into_iter().flat_map(|e| skin.points(e)).filter(|p| near(flat(**p))).copied().collect::<Vec<DVec3>>();
        let along: Vec<usize> = walls.iter().copied().filter(|&f| skin.is_wall_along(f, axis)).collect();
        let straight_walls = seen(&along);
        let Some(section_hull) = Hull::of(if straight_walls.len() < 3 { &rim } else { &straight_walls }.iter().copied().map(flat)) else { continue };
        let twin = found.iter().position(|(r, d, h, _)| !leaks && *r == of && d.cross(axis).length() <= ALONG && {
            let c = section_hull.centre;
            let (hu, hv) = d.any_orthonormal_pair();
            let p = u * c.x + v * c.y;
            h.past(DVec2::new(p.dot(hu), p.dot(hv))) <= 0.0
        });
        // A taper is as wide as its wider end; straight walls read the same from both.
        if twin.is_some_and(|i| straight_walls.len() >= 3 || section_hull.reach() <= found[i].2.reach()) {
            continue;
        }
        // What a bar meets on its way: every edge of the walls, less the mouths of openings further in.
        let further: BTreeSet<usize> = mouths.iter().filter(|m| region[m.host] == of && !leaks).flat_map(|m| m.edges.iter().copied()).collect();
        let in_sight = |segment: &Segment| segment.iter().all(|p| near(*p));
        let inward: Vec<usize> = edges_of(&walls).difference(&further).copied().collect();
        let mut meets = skin.drawn(inward.iter().copied(), flat);
        meets.retain(in_sight);
        let outline = skin.drawn(mouth.edges.iter().copied(), flat);
        let flats: Vec<DVec2> = skin.flats(&along, axis).into_iter().map(flat).collect();
        let circle_of = |&f: &usize| match faces[f].surface_info() {
            Some(surface) if surface.kind == SurfaceType::Cylinder => Some((flat(surface.origin?), surface.radius?)),
            Some(surface) if surface.kind == SurfaceType::Plane => None,
            _ => circle_through(&skin.of_face[f].iter().flat_map(|&e| skin.points(e)).map(|p| flat(*p)).collect::<Vec<_>>()),
        };
        let circles: Vec<(DVec2, f64)> = along.iter().filter_map(circle_of).collect();
        let mut along_walls = skin.drawn(edges_of(&along).into_iter(), flat);
        along_walls.retain(in_sight);
        let gaps = section_hull.gaps(if straight_walls.len() < 3 { &outline } else { &along_walls });
        let round = round_section(&section_hull).map(|(d, middle)| (on_a_cylinder(&skin, &along, d).unwrap_or(d), middle));
        let round = round.or_else(|| ribbed_round(&section_hull, &gaps, &circles));
        let (across, middle) = round.map_or_else(|| calipers(&section_hull, &gaps, &flats), |(d, middle)| ([d, d], middle));
        let leaning: Vec<usize> = walls.iter().copied().filter(|&f| !matches!(skin.summaries[f].surface.kind.as_str(), "plane" | "cylinder")).collect();
        let ends: Vec<f64> = straight_walls.iter().chain(&seen(&leaning)).chain(&rim).map(|p| p.dot(axis)).collect();
        let lo = ends.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let place_at = |p: DVec2, level: f64| u * p.x + v * p.y + axis * level;
        let bulging: Vec<Bulging> = walls
            .iter()
            .filter(|&f| skin.summaries[*f].surface.kind != "plane" && !along.contains(f))
            .map(|&f| Bulging::of(&faces[f], skin.is_free_form(f)))
            .collect();
        let faces_the_mouth = |normal: DVec3| normal.dot(axis).abs() >= FLOOR_LEAN * normal.length();
        // The largest bar that gets as far as `foot`.
        let bar_to = |foot: f64, meets: &[Segment], of_the_floor: &dyn Fn(DVec3, DVec3) -> bool| {
            let edges_leave = widest_bar(&section_hull, &outline, meets);
            let past_bulges = |bulges: &[DVec3]| {
                let met: Vec<Segment> = meets.iter().copied().chain(bulges.iter().map(|&p| [flat(p); 2])).collect();
                widest_bar(&section_hull, &outline, &met)
            };
            clear_of(&bulging, edges_leave, |p| [place_at(p, foot), place_at(p, hi)], past_bulges, of_the_floor)
        };
        // Under a pocket's straight walls is its floor, rounded or pointed, and a bar stops there;
        // a bowl or a taper is floor from its mouth down.
        let floor = straight_walls.iter().map(|p| p.dot(axis)).fold(hi, f64::min);
        // A floor may rise from its walls: under it all is material, where under a lip there is room.
        let over_material = |p: DVec3| {
            let above = p.dot(axis) - floor;
            above <= SAME_POINT_MM || state_of(p - axis * above) == PointState::Inside
        };
        let to_the_floor = |meets: &[Segment]| bar_to(floor, meets, &|p, normal| faces_the_mouth(normal) && over_material(p));
        let down_to_the_floor = || {
            let mut met = outline.clone();
            // The floor's own ridge or seam, or a lip's: which is asked only of one the bar runs into, since a thread takes long to answer.
            let mut unsettled: Vec<(DVec3, Vec<Segment>)> = Vec::new();
            for &e in &inward {
                let points = skin.points(e);
                let Some(top) = points.iter().copied().max_by(|a, b| a.dot(axis).total_cmp(&b.dot(axis))) else { continue };
                if top.dot(axis) <= floor + RIM_MM {
                    continue;
                }
                let above = |w: &&[DVec3]| w[0].dot(axis).max(w[1].dot(axis)) > floor + RIM_MM;
                let drawn: Vec<Segment> = points.windows(2).filter(above).map(|w| [flat(w[0]), flat(w[1])]).filter(in_sight).collect();
                let on_a_wall = skin.of_edge[e].iter().any(|f| along.contains(f));
                if !on_a_wall && skin.beside(e).iter().all(|side| faces_the_mouth(side.normal)) {
                    unsettled.push((top, drawn));
                } else {
                    met.extend(drawn);
                }
            }
            let mut bar = to_the_floor(&met);
            let runs_into = |bar: (DVec2, f64), drawn: &[Segment]| drawn.iter().any(|&s| to_segment(bar.0, s) < bar.1 - BULGE_MM);
            while let Some(i) = unsettled.iter().position(|(_, drawn)| runs_into(bar, drawn)) {
                let (top, drawn) = unsettled.swap_remove(i);
                if !over_material(top) {
                    met.extend(drawn);
                    bar = to_the_floor(&met);
                }
            }
            bar.1
        };
        let onward = Onward { skin: &skin, mouths: &mouths, region: &region, of, leaks, axis, foot: lo };
        let all_the_way = |(centre, bar): (DVec2, f64)| {
            onward.lets_through(mouth, &walls, flat, (centre, bar)).unwrap_or_else(|| {
                let past = |k: usize| place_at(centre + DVec2::from_angle(k as f64 * TAU / 8.0) * bar * END_RADIUS, lo - END_STEP_MM);
                (0..8).map(past).all(|p| state_of(p) == PointState::Outside)
            })
        };
        // A bar to a pocket's lowest point settles nothing, and against a free-form floor costs seconds.
        let (bar, through) = if onward.is_a_pocket(mouth) {
            (down_to_the_floor(), false)
        } else {
            let whole = bar_to(lo, &meets, &|p, normal| p.dot(axis) - lo <= SAME_POINT_MM && faces_the_mouth(normal));
            match all_the_way(whole) {
                true => (whole.1, true),
                false => (down_to_the_floor(), false),
            }
        };
        let place = its_own_circle(&skin, &along, axis, across).map_or(middle, flat);
        let leading = axis.to_array().into_iter().fold(0.0_f64, |best, c| if c.abs() > best.abs() { c } else { best });
        let mut numbers: Vec<u32> = walls.iter().map(|&f| (first_face + f) as u32).collect();
        numbers.sort_unstable();
        let opening = (
            of,
            axis,
            section_hull,
            OpeningMeasure {
                body: body.name.map(str::to_owned),
                across_mm: across,
                bar_mm: if 2.0 * bar >= across[0] - ROUND_MM { across[0] } else { 2.0 * bar },
                round: round.is_some(),
                axis: (if leading < 0.0 { -axis } else { axis }).to_array(),
                center: place_at(place, (lo + hi) / 2.0).to_array(),
                depth_mm: hi - lo,
                through,
                tags: tags_of(summaries, if along.is_empty() { &walls } else { &along }),
                faces: numbers,
                holds: Vec::new(),
            },
        );
        match twin {
            Some(i) => found[i] = opening,
            None => found.push(opening),
        }
    }
    found.into_iter().map(|(.., opening)| opening).collect()
}

/// That diameter off the exact cylinder it was sampled from.
fn on_a_cylinder(skin: &Skin, walls: &[usize], diameter: f64) -> Option<f64> {
    walls.iter().filter_map(|&f| skin.summaries[f].surface.radius).map(|r| 2.0 * r).find(|d| (d - diameter).abs() <= ROUND_MM)
}

/// A point on the axis of the one circle a section is cut from: a D-bore is
/// placed by its shaft's axis, a slot, with two, by its middle.
fn its_own_circle(skin: &Skin, walls: &[usize], axis: DVec3, across: [f64; 2]) -> Option<DVec3> {
    let mut circles = walls
        .iter()
        .filter(|&&f| skin.summaries[f].surface.kind == "cylinder")
        .flat_map(|&f| &skin.of_face[f])
        .filter_map(|&e| skin.map.edge(e).curve_info()?.circle)
        .map(|circle| (circle.center, circle.radius));
    let (at, radius) = circles.next()?;
    let one = circles.all(|(p, r)| (r - radius).abs() <= ROUND_MM && (p - at).cross(axis).length() <= ROUND_MM);
    (one && across.iter().any(|w| (w - 2.0 * radius).abs() <= ROUND_MM)).then_some(at)
}

fn tags_of(summaries: &[FaceSummary], walls: &[usize]) -> Vec<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    walls.iter().flat_map(|&f| &summaries[f].tags).for_each(|tag| *count.entry(tag).or_default() += 1);
    count.into_iter().filter(|(_, n)| *n == walls.len()).map(|(tag, _)| tag.to_owned()).collect()
}

/// Notes in each opening the bodies standing in it that one of the part's
/// checks names with the opening's own: a body whose fit there is measured is
/// what the opening is for.
pub fn note_what_stands_in(openings: &mut [OpeningMeasure], bodies: &[Body], doc: &Doc) {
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

/// Places a body standing in `opening` would fill one of.
fn where_it_would_stand(opening: &OpeningMeasure) -> [DVec3; 7] {
    let axis = DVec3::from(opening.axis);
    let centre = DVec3::from(opening.center);
    let (u, v) = axis.any_orthonormal_pair();
    let out = opening.bar_mm / 2.0 * HELD_AT;
    let part_way = axis * opening.depth_mm * 0.45;
    [centre, centre + u * out, centre - u * out, centre + v * out, centre - v * out, centre + part_way, centre - part_way]
}
