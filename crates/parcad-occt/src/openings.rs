//! Every opening of a finished body, holes and pockets of any section, and
//! what each measures: docs/PERCEPTION.md §49.
//!
//! An opening is what a face is missing: a loop of edges inside a face whose
//! far side turns into the material. The faces past that loop, up to the next
//! such loop, are its walls, so a counterbore is a blind opening above a
//! through one, as `HoleMeasure` reads it. Its section is what a caliper reads
//! across those walls that run along it: the least width, and the width square
//! to that one. Nothing here knows what the opening was meant to be.

use crate::perceive::Body;
use crate::protocol::{FaceSummary, OpeningMeasure};
use glam::{DVec2, DVec3};
use opencascade::inspect::EdgeFaceMap;
use opencascade::primitives::{Edge, Face, PointState, SolidProbe};
use parcad_core::graph::Doc;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

/// How far a sampled edge's chords may stray from it, mm: under the third
/// decimal a reply carries.
const CHORD_MM: f64 = 2e-4;
/// A wall runs along the opening within this sine.
const ALONG: f64 = 1e-3;
/// An opening may lean this far from square to its mouth, as a cosine.
const STEEPEST_LEAN: f64 = 0.3;
/// Two faces that meet flatter than this turn no corner.
const SMOOTH_COS: f64 = 0.999_847_7;
/// Two edges end at one point within this.
const SAME_POINT_MM: f64 = 1e-5;
/// A point this near the mouth's outline is inside it.
const RIM_MM: f64 = 1e-3;
/// A section this near a circle everywhere is round.
const ROUND_MM: f64 = 2e-3;
/// A caliper's jaw turns this far to sit on a flat, 25°, as a cosine: a key's
/// corner is 12 to 14° off its middle, a teardrop's roof 45°.
const JAW_TURN: f64 = 0.906;
/// How far past an opening's end it is tested for material, mm, and how far
/// out toward its wall, as a share of the bar's radius: `perceive`'s own.
const END_STEP_MM: f64 = 0.05;
const END_RADIUS: f64 = 0.99;
const CLASSIFY_MM: f64 = 1e-6;
/// How far out from the middle of an opening a body standing in it is looked
/// for, as a share of the bar that goes in: a bushing has no middle.
const HELD_AT: f64 = 0.85;

/// One loop of edges missing from a face, whose far side goes into the body.
struct Mouth {
    /// The face the loop is in.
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
        Self { faces, summaries, map, of_face, of_edge, sampled, straight }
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

    /// The loop as a mouth, or nothing where it is the foot of a boss.
    fn mouth(&self, host: usize, edges: Vec<usize>) -> Option<Mouth> {
        let mut into = 0.0;
        let mut out = DVec3::ZERO;
        let mut walls = BTreeSet::new();
        for &e in &edges {
            let edge = self.map.edge(e);
            let sides = self.map.adjacent_faces(&edge);
            let here = sides.iter().find(|s| s.face == host)?;
            let there = sides.iter().find(|s| s.face != host)?;
            walls.insert(there.face);
            let length = length_of(&edge);
            out += here.normal * length;
            let turns_in = if here.normal.dot(there.normal) >= SMOOTH_COS {
                (DVec3::from(self.summaries[there.face].centroid) - here.at).dot(here.normal) < 0.0
            } else {
                here.normal.cross(here.along).dot(there.normal) < 0.0
            };
            into += if turns_in { length } else { -length };
        }
        (into > 0.0).then(|| Mouth { host, out: out.normalize_or_zero(), edges, walls })
    }

    fn points(&self, edge: usize) -> &[DVec3] {
        self.sampled[edge].get_or_init(|| self.map.edge(edge).approximation_within(CHORD_MM).collect())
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

    /// Whether a free-form face is a wall along `axis`: every straight edge it
    /// has runs that way. A twisted wall has two that lean apart.
    fn swept_along(&self, face: usize, axis: DVec3) -> bool {
        if matches!(self.summaries[face].surface.kind.as_str(), "plane" | "cylinder" | "cone" | "sphere" | "torus") {
            return false;
        }
        let mut straight = self.of_face[face].iter().filter_map(|&e| self.straight(e)).peekable();
        straight.peek().is_some() && straight.all(|d| d.cross(axis).length() <= ALONG)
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
    let mut candidates = vec![mouth.out];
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
    for d in candidates {
        if d.dot(mouth.out).abs() < STEEPEST_LEAN {
            continue;
        }
        let area: f64 = walls.iter().filter(|&&f| skin.runs_along(f, d) || skin.swept_along(f, d)).map(|&f| skin.summaries[f].area_mm2).sum();
        if area > best.1 * (1.0 + 1e-9) {
            best = (d, area);
        }
    }
    if best.0.dot(mouth.out) < 0.0 { -best.0 } else { best.0 }
}

fn cross(o: DVec2, a: DVec2, b: DVec2) -> f64 {
    (a - o).perp_dot(b - o)
}

fn angle(d: DVec2) -> f64 {
    d.y.atan2(d.x)
}

/// The convex hull of `points`, anticlockwise.
fn hull(mut points: Vec<DVec2>) -> Vec<DVec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| a.distance(*b) <= 1e-9);
    if points.len() < 3 {
        return points;
    }
    let half = |points: &mut dyn Iterator<Item = DVec2>| {
        let mut side: Vec<DVec2> = Vec::new();
        for p in points {
            while side.len() >= 2 && cross(side[side.len() - 2], side[side.len() - 1], p) <= 0.0 {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut lower = half(&mut points.iter().copied());
    lower.extend(half(&mut points.iter().rev().copied()));
    lower
}

/// What a caliper reads across `hull`: the least width and the width square to
/// it, and the middle of the two. A round bore with a keyway is 10 across in a
/// whole fan of directions; of those the second width is the longest, taken
/// square to a flat where one of `flats`, the walls' own directions, is within
/// [`JAW_TURN`] of it: 11.4 over the key, not 11.57 to its corner.
fn calipers(hull: &Hull, flats: &[DVec2]) -> ([f64; 2], DVec2) {
    let span = |d: DVec2| hull.corners.iter().map(|p| d.dot(*p)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    let width = |d: DVec2| span(d).1 - span(d).0;
    let both_ways = |d: DVec2| [d, d.perp()].map(|d| (d, width(d)));
    let sides: Vec<(DVec2, f64)> =
        hull.sides().map(|[a, b]| (b - a).normalize_or_zero()).filter(|d| *d != DVec2::ZERO).flat_map(both_ways).collect();
    let on_flats: Vec<(DVec2, f64)> = flats.iter().copied().flat_map(both_ways).collect();
    let least = sides.iter().chain(&on_flats).map(|(_, w)| *w).fold(f64::INFINITY, f64::min);
    let as_narrow = |jaws: &[(DVec2, f64)]| jaws.iter().filter(|(_, w)| *w <= least + ROUND_MM).map(|(d, _)| *d).collect::<Vec<_>>();
    let (sides, on_flats) = (as_narrow(&sides), as_narrow(&on_flats));
    let Some(longest) = sides.iter().chain(&on_flats).copied().max_by(|a, b| width(a.perp()).total_cmp(&width(b.perp()))) else {
        return ([0.0; 2], DVec2::ZERO);
    };
    let turned = |d: &DVec2| d.dot(longest).abs();
    let across = on_flats.into_iter().filter(|d| turned(d) >= JAW_TURN).max_by(|a, b| turned(a).total_cmp(&turned(b))).unwrap_or(longest);
    let middle = [across, across.perp()].into_iter().map(|d| d * (span(d).0 + span(d).1) / 2.0).sum();
    ([width(across), width(across.perp())], middle)
}

/// The corners of the box around `points`.
fn extents(points: &[DVec2]) -> (DVec2, DVec2) {
    points.iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// A convex outline that says of a point where it stands without walking the
/// whole of it: a rim sampled to [`CHORD_MM`] has a thousand corners.
struct Hull {
    /// Corners anticlockwise, the least angle about `centre` first.
    corners: Vec<DVec2>,
    centre: DVec2,
    angles: Vec<f64>,
}

impl Hull {
    /// The hull of `points`; nothing where they enclose no area.
    fn of(points: impl Iterator<Item = DVec2>) -> Option<Self> {
        let mut corners = hull(points.collect());
        if corners.len() < 3 {
            return None;
        }
        let centre = corners.iter().sum::<DVec2>() / corners.len() as f64;
        let least = (0..corners.len()).min_by(|&a, &b| angle(corners[a] - centre).total_cmp(&angle(corners[b] - centre)))?;
        corners.rotate_left(least);
        let angles = corners.iter().map(|c| angle(*c - centre)).collect();
        Some(Self { corners, centre, angles })
    }

    fn sides(&self) -> impl Iterator<Item = [DVec2; 2]> + '_ {
        (0..self.corners.len()).map(|i| [self.corners[i], self.corners[(i + 1) % self.corners.len()]])
    }

    /// How far `p` is past the side it faces; negative inside.
    fn past(&self, p: DVec2) -> f64 {
        let n = self.corners.len();
        let from = (self.angles.partition_point(|a| *a <= angle(p - self.centre)) + n - 1) % n;
        let (a, b) = (self.corners[from], self.corners[(from + 1) % n]);
        -cross(a, b, p) / a.distance(b)
    }
}

fn to_segment(p: DVec2, [a, b]: [DVec2; 2]) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// The largest circle inside `hull` that no segment enters: its centre and radius.
fn widest_bar(hull: &Hull, segments: &[[DVec2; 2]]) -> (DVec2, f64) {
    let (lo, hi) = extents(&hull.corners);
    // Runs of neighbours with the box round each, so a point far from a run skips it whole.
    let runs: Vec<(DVec2, DVec2, &[[DVec2; 2]])> = segments
        .chunks(16)
        .map(|run| {
            let (lo, hi) = extents(run.as_flattened());
            (lo, hi, run)
        })
        .collect();
    // The clear radius at `p`, or anything no more than `beat` once it cannot be more.
    let room = |p: DVec2, beat: f64| {
        if hull.past(p) > 0.0 {
            return -1.0;
        }
        let mut clear = f64::INFINITY;
        for (lo, hi, run) in &runs {
            if p.distance(p.clamp(*lo, *hi)) < clear {
                clear = run.iter().map(|s| to_segment(p, *s)).fold(clear, f64::min);
                if clear <= beat {
                    break;
                }
            }
        }
        clear
    };
    let mut best = (hull.centre, -1.0);
    best.1 = room(best.0, -1.0);
    const GRID: usize = 24;
    for i in 1..GRID {
        for j in 1..GRID {
            let p = lo + (hi - lo) * DVec2::new(i as f64, j as f64) / GRID as f64;
            let r = room(p, best.1);
            if r > best.1 {
                best = (p, r);
            }
        }
    }
    let mut step = (hi - lo).max_element() / GRID as f64;
    while step > 1e-6 {
        let from = best.0;
        for k in 0..16 {
            let p = from + DVec2::from_angle(k as f64 * std::f64::consts::TAU / 16.0) * step;
            let r = room(p, best.1);
            if r > best.1 {
                best = (p, r);
            }
        }
        if best.0 == from {
            step *= 0.5;
        }
    }
    best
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
    /// Whether a bar whose sides are `bar` leaves past the far end, read off
    /// the topology; nothing where that does not settle it. Asking the solid
    /// about a point costs tens of milliseconds on a part with free-form faces.
    fn lets_through(&self, mouth: &Mouth, walls: &[usize], flat: impl Fn(DVec3) -> DVec2, bar: &[DVec2]) -> Option<bool> {
        if self.leaks {
            return None;
        }
        let mut others = self
            .mouths
            .iter()
            .filter(|other| !std::ptr::eq(*other, mouth))
            .filter(|other| self.region[other.host] == self.of || other.walls.iter().any(|&f| self.region[f] == self.of))
            .peekable();
        // Walls closed everywhere but at this mouth are a pocket's.
        if others.peek().is_none() {
            return Some(false);
        }
        let passes = |other: &Mouth| {
            let rim: Vec<[DVec2; 2]> = other
                .edges
                .iter()
                .flat_map(|&e| {
                    let points: Vec<DVec2> = self.skin.points(e).iter().copied().map(&flat).collect();
                    points.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>()
                })
                .collect();
            bar.iter().all(|&p| within(&rim, p))
        };
        if others.any(passes) {
            return Some(true);
        }
        let floored = walls.iter().any(|&f| {
            let face = &self.skin.summaries[f];
            face.surface.kind == "plane"
                && face.surface.direction.is_some_and(|n| DVec3::from(n).cross(self.axis).length() <= ALONG)
                && (DVec3::from(face.centroid).dot(self.axis) - self.foot).abs() <= END_STEP_MM
        });
        floored.then_some(false)
    }
}

/// Whether `p` is inside the outline `rim` draws, its segments in any order.
fn within(rim: &[[DVec2; 2]], p: DVec2) -> bool {
    rim.iter().filter(|[a, b]| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)).count() % 2 == 1
}

/// Every opening of `body`, in the order of the faces their mouths are in.
/// `first_face` is the body's first face in the part's numbering.
pub fn openings(body: &Body, summaries: &[FaceSummary], first_face: usize) -> Vec<OpeningMeasure> {
    let faces: Vec<Face> = body.shape.faces().collect();
    if body.surface || faces.len() != summaries.len() {
        return Vec::new();
    }
    let skin = Skin::of(body, &faces, summaries);
    let mouths: Vec<Mouth> =
        (0..faces.len()).flat_map(|f| skin.inner_loops(f).into_iter().map(move |edges| (f, edges))).filter_map(|(f, edges)| skin.mouth(f, edges)).collect();
    if mouths.is_empty() {
        return Vec::new();
    }
    let region = regions(&skin, &mouths);

    // Mouths of one region that run the same way over the same place are two ends of one opening.
    let mut found: Vec<(usize, DVec3, Hull, OpeningMeasure)> = Vec::new();
    for mouth in &mouths {
        let of = region[*mouth.walls.first().expect("a mouth has a wall")];
        let leaks = region[mouth.host] == of;
        // A loop the walls lead round is no boundary of theirs: then only what touches it is its walls.
        let walls: Vec<usize> = if leaks { mouth.walls.iter().copied().collect() } else { (0..faces.len()).filter(|&f| region[f] == of).collect() };
        let axis = runs(&skin, mouth, &walls);
        let (u, v) = axis.any_orthonormal_pair();
        let flat = |p: &DVec3| DVec2::new(p.dot(u), p.dot(v));
        let rim: Vec<DVec3> = mouth.edges.iter().flat_map(|&e| skin.points(e)).copied().collect();
        let Some(mouth_hull) = Hull::of(rim.iter().map(flat)) else { continue };
        let near = |p: DVec2| mouth_hull.past(p) <= RIM_MM;

        let edges_of = |set: &[usize]| set.iter().flat_map(|&f| skin.of_face[f].iter().copied()).collect::<BTreeSet<usize>>();
        // A wall counts where the mouth can see it: a wider cavity below is another size.
        let seen = |set: &[usize]| edges_of(set).into_iter().flat_map(|e| skin.points(e)).filter(|p| near(flat(p))).copied().collect::<Vec<DVec3>>();
        let along: Vec<usize> = walls.iter().copied().filter(|&f| skin.runs_along(f, axis) || skin.swept_along(f, axis)).collect();
        let straight_walls = seen(&along);
        let Some(section_hull) = Hull::of(if straight_walls.len() < 3 { &rim } else { &straight_walls }.iter().map(flat)) else { continue };
        if found.iter().any(|(r, d, h, _)| !leaks && *r == of && d.cross(axis).length() <= ALONG && {
            let c = section_hull.centre;
            let (hu, hv) = d.any_orthonormal_pair();
            let p = u * c.x + v * c.y;
            h.past(DVec2::new(p.dot(hu), p.dot(hv))) <= 0.0
        }) {
            continue;
        }
        // What a bar meets on its way: every edge of the walls, less the mouths of openings further in.
        let further: HashSet<usize> = mouths.iter().filter(|m| region[m.host] == of && !leaks).flat_map(|m| m.edges.iter().copied()).collect();
        let mut meets: Vec<[DVec2; 2]> = Vec::new();
        for e in edges_of(&walls).into_iter().filter(|e| !further.contains(e)) {
            let points = skin.points(e);
            meets.extend(points.windows(2).map(|w| [flat(&w[0]), flat(&w[1])]).filter(|s| near(s[0]) && near(s[1])));
        }
        let flats: Vec<DVec2> = along
            .iter()
            .map(|&f| &skin.summaries[f].surface)
            .filter(|surface| surface.kind == "plane")
            .filter_map(|surface| surface.direction)
            .map(|normal| flat(&axis.cross(DVec3::from(normal)).normalize_or_zero()))
            .collect();
        let round = round_section(&section_hull).map(|(d, middle)| (on_a_cylinder(&skin, &along, d).unwrap_or(d), middle));
        let (across, middle) = round.map_or_else(|| calipers(&section_hull, &flats), |(d, middle)| ([d, d], middle));
        let (centre, bar) = widest_bar(&section_hull, &meets);
        let leaning: Vec<usize> = walls.iter().copied().filter(|&f| !matches!(skin.summaries[f].surface.kind.as_str(), "plane" | "cylinder")).collect();
        let ends: Vec<f64> = straight_walls.iter().chain(&seen(&leaning)).chain(&rim).map(|p| p.dot(axis)).collect();
        let lo = ends.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let bar_sides = [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y].map(|side| centre + side * bar * END_RADIUS);
        let onward = Onward { skin: &skin, mouths: &mouths, region: &region, of, leaks, axis, foot: lo };
        let through = onward.lets_through(mouth, &walls, |p| flat(&p), &bar_sides).unwrap_or_else(|| {
            let past = bar_sides.map(|p| u * p.x + v * p.y + axis * (lo - END_STEP_MM));
            body.shape.classify_points(&past, CLASSIFY_MM).iter().all(|state| *state == PointState::Outside)
        });
        let place = its_own_circle(&skin, &along, axis, across).map_or(middle, |c| flat(&c));
        let leading = axis.to_array().into_iter().fold(0.0_f64, |best, c| if c.abs() > best.abs() { c } else { best });
        let mut numbers: Vec<u32> = walls.iter().map(|&f| (first_face + f) as u32).collect();
        numbers.sort_unstable();
        found.push((
            of,
            axis,
            section_hull,
            OpeningMeasure {
                body: body.name.map(str::to_owned),
                across_mm: across,
                bar_mm: if 2.0 * bar >= across[0] - ROUND_MM { across[0] } else { 2.0 * bar },
                round: round.is_some(),
                axis: (if leading < 0.0 { -axis } else { axis }).to_array(),
                center: (u * place.x + v * place.y + axis * (lo + hi) / 2.0).to_array(),
                depth_mm: hi - lo,
                through,
                tags: tags_of(summaries, if along.is_empty() { &walls } else { &along }),
                faces: numbers,
                holds: Vec::new(),
            },
        ));
    }
    found.into_iter().map(|(.., opening)| opening).collect()
}

/// The diameter of a section that is a circle all the way round, and its middle.
fn round_section(hull: &Hull) -> Option<(f64, DVec2)> {
    let (lo, hi) = extents(&hull.corners);
    let centre = (lo + hi) / 2.0;
    let most = hull.corners.iter().map(|p| p.distance(centre)).fold(0.0, f64::max);
    let least = hull.sides().map(|side| to_segment(centre, side)).fold(f64::INFINITY, f64::min);
    (most - least <= ROUND_MM).then_some((2.0 * most, centre))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Points on a circle of `r` from `from` to `to` degrees.
    fn arc(r: f64, from: f64, to: f64) -> impl Iterator<Item = DVec2> {
        (0..=720).map(move |i| DVec2::from_angle((from + (to - from) * i as f64 / 720.0).to_radians()) * r)
    }

    fn reads(points: impl Iterator<Item = DVec2>, flats: &[DVec2]) -> [f64; 2] {
        calipers(&Hull::of(points).unwrap(), flats).0
    }

    fn near(got: [f64; 2], want: [f64; 2]) {
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 3e-3), "{got:?} is not {want:?}");
    }

    #[test]
    fn a_caliper_reads_the_section_a_request_names() {
        let half = (9.0_f64 - 6.25).sqrt();
        let flat_at = 2.5_f64.atan2(half).to_degrees();
        near(reads(arc(3.0, 180.0 - flat_at, 360.0 + flat_at), &[DVec2::X]), [5.5, 6.0]);
        near(reads((0..6).map(|i| DVec2::from_angle(f64::from(i) * std::f64::consts::FRAC_PI_3) * 10.0 / 3f64.sqrt()), &[]), [10.0, 20.0 / 3f64.sqrt()]);
        let key = [DVec2::new(1.5, 6.4), DVec2::new(-1.5, 6.4)];
        near(reads(arc(5.0, 0.0, 360.0).chain(key), &[DVec2::X, DVec2::Y]), [10.0, 11.4]);
    }

    /// A roof at 45° is a flat the jaws could sit on, and 6.6 across both ways.
    #[test]
    fn a_teardrop_is_read_to_its_point() {
        let roof = [DVec2::from_angle(std::f64::consts::FRAC_PI_4), DVec2::from_angle(3.0 * std::f64::consts::FRAC_PI_4)];
        near(reads(arc(3.3, 0.0, 360.0).chain([DVec2::new(0.0, 3.3 * 2f64.sqrt())]), &roof), [6.6, 3.3 + 3.3 * 2f64.sqrt()]);
        let cut = [DVec2::new(-0.6, 4.0), DVec2::new(0.6, 4.0)];
        near(reads(arc(3.3, 0.0, 360.0).chain(cut), &[roof[0], roof[1], DVec2::X]), [6.6, 7.3]);
    }

    #[test]
    fn a_hull_knows_which_side_a_point_is_past() {
        let square = Hull::of([(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0), (2.0, 2.0)].into_iter().map(|(x, y)| DVec2::new(x, y))).unwrap();
        assert_eq!(square.corners.len(), 4);
        for (p, past) in [((2.0, 2.0), -2.0), ((5.0, 2.0), 1.0), ((-1.0, 2.0), 1.0), ((2.0, 4.5), 0.5), ((3.5, 2.0), -0.5), ((2.0, -0.25), 0.25)] {
            assert!((square.past(DVec2::new(p.0, p.1)) - past).abs() < 1e-12, "{p:?}");
        }
        assert!(round_section(&square).is_none());
        let (d, middle) = round_section(&Hull::of(arc(3.0, 0.0, 360.0).map(|p| p + DVec2::X)).unwrap()).unwrap();
        assert!((d - 6.0).abs() < 1e-9 && middle.distance(DVec2::X) < 1e-9);
    }
}
