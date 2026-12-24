//! How loosely a body stands in a hole of another: the widest gap between the
//! hole's walls and what stands in it. A `clear` check reads the least one,
//! which a hole of any wrong shape keeps as long as it is wide enough.
//! docs/PERCEPTION.md §50.
//!
//! Both are cut square to the hole at [`CUTS`] heights. In one cut the gap at
//! a point of the wall is how far it is to the nearest thing in the hole,
//! counted wall to wall, and the widest of those is the cut's. A rounded or
//! chamfered corner of what stands there is drawn out to the point its sides
//! run to: a sharp pocket round it holds it no looser for that. The middle one
//! of the cuts answers for the hole, so a chamfer, a groove or a relief over
//! less than half its length does not. Nothing here knows a key from a flat.

use super::section::{on_segment, to_segment, within, Hull, Segment, CHORD_MM, RIM_MM};
use super::{ALONG, SAME_POINT_MM};
use glam::{DVec2, DVec3};
use opencascade::primitives::{BooleanShape, Compound, Face, Shape};
use opencascade::surfacing::plane_face;
use crate::protocol::OpeningMeasure;

const CUTS: usize = 9;
/// Where in its share of the length each cut is: off the middle, where a part's own faces like to lie.
const CUT_AT: f64 = 0.47;
/// After this many cuts in which it stands beside the hole, it does not stand in it.
const BESIDE_IT: usize = 3;
/// Points along the walls are this far apart, mm, and the widest place is then
/// closed in on between its neighbours.
const STEP_MM: f64 = 0.1;
const CLOSING_IN: usize = 24;
/// The widest a rounding or a chamfer is beside a side it joins. A straight
/// one any wider may be a side of its own: a heptagon has no chamfers.
const ROUNDING: f64 = 1.0;
const CHAMFER: f64 = 0.5;
/// Two sides closer than 30° to one another are the end of a slot and no corner.
const SLOT_COS: f64 = 0.866;
/// How far behind a blunted corner to look for material, as a share of what was taken off it.
const BEHIND_IT: f64 = 0.1;
/// Past the hole's own widths the sheet it is cut with reaches this far, mm.
const PAST_THE_WALLS_MM: f64 = 1.0;

/// The widest gap round a body in a hole.
#[derive(Clone, Copy)]
pub(super) struct Loosest {
    pub mm: f64,
    /// A point of the hole's wall, then the nearest of what stands in it.
    pub at: [DVec3; 2],
    /// How much of the hole the body takes up, as a share of its section.
    pub fills: f64,
}

/// Where one opening runs, and how wide it is.
#[derive(Clone, Copy)]
struct Bore {
    /// Its place among the part's openings.
    opening: usize,
    center: DVec3,
    depth: f64,
    widest: f64,
    bar: f64,
}

impl Bore {
    fn meets(&self, (low, high): (DVec3, DVec3), along: DVec3) -> bool {
        let half = along * self.depth / 2.0 + DVec3::splat(self.widest / 2.0);
        low.cmple(self.center + half).all() && high.cmpge(self.center - half).all()
    }
}

/// One hole, or several of a body in one line: a counterbore and its bore.
pub(super) struct InLine {
    bores: Vec<Bore>,
    axis: DVec3,
}

impl InLine {
    /// Of `openings`, those listed in `own`, with the ones that look through
    /// one another taken as one.
    pub fn of(openings: &[OpeningMeasure], own: &[usize]) -> Vec<Self> {
        let mut lines: Vec<Self> = Vec::new();
        for &i in own {
            let o = &openings[i];
            let axis = DVec3::from(o.axis);
            let bore = Bore {
                opening: i,
                center: DVec3::from(o.center),
                depth: o.depth_mm,
                widest: o.across_mm[0].hypot(o.across_mm[1]),
                bar: o.bar_mm,
            };
            let through = |other: &Bore| (bore.center - other.center).cross(axis).length() < bore.bar.min(other.bar) / 2.0;
            match lines.iter_mut().find(|line| line.axis.cross(axis).length() <= ALONG && line.bores.iter().any(through)) {
                Some(line) => line.bores.push(bore),
                None => lines.push(Self { bores: vec![bore], axis }),
            }
        }
        lines
    }

    pub fn openings(&self) -> impl Iterator<Item = usize> + '_ {
        self.bores.iter().map(|bore| bore.opening)
    }

    /// Only the openings `body`'s own box comes into; none where it comes into no one of them.
    pub fn reached_by(mut self, body: &Shape) -> Option<Self> {
        let bounds = body.bounds_enclosing()?;
        let along = self.axis.abs();
        self.bores.retain(|bore| bore.meets(bounds, along));
        (!self.bores.is_empty()).then_some(self)
    }

    /// Whether `body` may stand in one of them too.
    pub fn has_in_reach(&self, body: &Shape) -> bool {
        body.bounds_enclosing().is_some_and(|bounds| self.bores.iter().any(|bore| bore.meets(bounds, self.axis.abs())))
    }

    /// Where along the axis to cut: evenly over the lengths `held` reaches into.
    fn heights(&self, held: &Shape) -> Vec<f64> {
        let Some((low, high)) = held.bounds_enclosing() else { return Vec::new() };
        let middle = ((low + high) / 2.0).dot(self.axis);
        let half = ((high - low) / 2.0).dot(self.axis.abs());
        let lengths: Vec<(f64, f64)> = self
            .bores
            .iter()
            .map(|bore| (bore.center.dot(self.axis), bore.depth / 2.0))
            .map(|(at, reach)| ((at - reach).max(middle - half), (at + reach).min(middle + half)))
            .filter(|(from, to)| to > from)
            .collect();
        let whole: f64 = lengths.iter().map(|(from, to)| to - from).sum();
        let along = |mut t: f64| {
            for (from, to) in &lengths {
                if t <= to - from {
                    return Some(from + t);
                }
                t -= to - from;
            }
            None
        };
        (0..CUTS).filter_map(|k| along((k as f64 + CUT_AT) / CUTS as f64 * whole)).collect()
    }

    /// The widest gap round `held`; none where it does not stand in the hole. `walls` are the hole's own faces,
    /// `beside` whatever else may stand there: a key let into its keyway.
    pub fn loosest(&self, walls: Vec<Face>, held: &Shape, beside: &[&Shape]) -> Option<Loosest> {
        let (u, v) = self.axis.any_orthonormal_pair();
        let reach = self.bores.iter().map(|bore| bore.widest).fold(0.0, f64::max) + PAST_THE_WALLS_MM;
        let center = self.bores[0].center;
        let walls = Shape::from(Compound::from_shapes(walls.into_iter().map(Shape::from)));
        let mut cuts: Vec<Loosest> = Vec::new();
        let mut missed = 0;
        for height in self.heights(held) {
            let on_axis = center + self.axis * (height - center.dot(self.axis));
            let Ok(sheet) = plane_face(on_axis, self.axis, reach) else { continue };
            let cut = |shape: &Shape| BooleanShape::common(&sheet, shape).shape;
            let flat = |p: DVec3| DVec2::new((p - on_axis).dot(u), (p - on_axis).dot(v));
            let held_edges = edges(&cut(held), flat);
            let held_there = drawn(&held_edges);
            if held_there.is_empty() {
                continue;
            }
            let rings = around(edges(&BooleanShape::section(&sheet, &walls), flat), &held_there);
            if rings.is_empty() {
                missed += 1;
                if cuts.is_empty() && missed == BESIDE_IT {
                    return None;
                }
                continue;
            }
            let fills = filled(&rings, &held_there);
            let mut inside = vec![sharpened(&held_edges)];
            inside.extend(beside.iter().map(|shape| sharpened(&edges(&cut(shape), flat))));
            let placed = |p: DVec2| on_axis + u * p.x + v * p.y;
            // Of a body that is both in the hole and round it, what is round it is no nearer to the wall.
            let mut near = inside.clone();
            near.iter_mut().for_each(|outline| outline.retain(|side| side.iter().any(|p| rings.iter().any(|ring| ring.goes_round(*p)))));
            let wall: Vec<Segment> = rings.iter().flat_map(|ring| ring.drawn.iter().copied()).collect();
            cuts.extend(widest(&wall, &inside, &near).map(|(mm, at)| Loosest { mm, at: at.map(placed), fills }));
        }
        cuts.sort_by(|a, b| a.mm.total_cmp(&b.mm));
        cuts.get(cuts.len().checked_sub(1)? / 2).copied()
    }
}

fn segments(points: &[DVec2]) -> impl Iterator<Item = Segment> + '_ {
    points.windows(2).map(|ends| [ends[0], ends[1]]).filter(|[a, b]| a.distance(*b) > 1e-9)
}

/// The edges of a cut, each as its points.
fn edges(cut: &Shape, flat: impl Fn(DVec3) -> DVec2) -> Vec<Vec<DVec2>> {
    cut.edges().map(|edge| edge.approximation_within(CHORD_MM).map(&flat).collect()).collect()
}

fn drawn(edges: &[Vec<DVec2>]) -> Vec<Segment> {
    edges.iter().flat_map(|edge| segments(edge)).collect()
}

/// `edges` with each blunted corner, a rounding or a chamfer between two
/// straight sides, drawn out to where those two meet.
fn sharpened(edges: &[Vec<DVec2>]) -> Vec<Segment> {
    let whole = drawn(edges);
    let mut sharp = Vec::new();
    for (i, edge) in edges.iter().enumerate() {
        let [from, to] = ends(edge);
        let point = match [from, to].map(|end| side_from(edges, i, end)) {
            [Some(one), Some(other)] => meeting(one, other),
            _ => None,
        };
        // Material behind it: the fillet at the root of a key is no corner of the shaft.
        let point = point.filter(|point| within(&whole, from.lerp(to, 0.5).lerp(*point, -BEHIND_IT)));
        match point {
            Some(point) => sharp.extend([[from, point], [point, to]]),
            None => sharp.extend(segments(edge)),
        }
    }
    sharp
}

/// The straight side that goes on from `end` of an edge, from there, where the edge is small enough beside it to be its blunted corner.
fn side_from(edges: &[Vec<DVec2>], edge: usize, end: DVec2) -> Option<Segment> {
    let width = |i: usize| ends(&edges[i])[0].distance(ends(&edges[i])[1]);
    let mut meeting = (0..edges.len()).filter(|&i| i != edge && ends(&edges[i]).iter().any(|p| p.distance(end) <= SAME_POINT_MM));
    let (next, None) = (meeting.next()?, meeting.next()) else { return None };
    let straight = |i: usize| edges[i].iter().all(|p| to_segment(*p, ends(&edges[i])) <= RIM_MM);
    let [a, b] = ends(&edges[next]);
    let most = if straight(edge) { CHAMFER } else { ROUNDING };
    (straight(next) && width(edge) <= most * width(next)).then_some(if a.distance(end) <= b.distance(end) { [a, b] } else { [b, a] })
}

/// Where two sides, each drawn from the corner between them, would meet if they ran on into it.
fn meeting([a, a_far]: Segment, [b, b_far]: Segment) -> Option<DVec2> {
    let (along_a, along_b) = ((a - a_far).normalize(), (b - b_far).normalize());
    let turn = along_a.perp_dot(along_b);
    if turn.abs() < ALONG || along_a.dot(along_b) > SLOT_COS {
        return None;
    }
    let (on_a, on_b) = ((b - a).perp_dot(along_b) / turn, (b - a).perp_dot(along_a) / turn);
    (on_a > 0.0 && on_b > 0.0).then(|| a + along_a * on_a)
}

/// A stretch of the hole's wall in one cut that goes round something.
struct Ring {
    drawn: Vec<Segment>,
    /// A wall another hole breaks into is taken as if it closed straight across.
    hull: Hull,
    closed: bool,
}

impl Ring {
    fn goes_round(&self, p: DVec2) -> bool {
        self.on(p) || if self.closed { within(&self.drawn, p) } else { self.hull.past(p) < 0.0 }
    }

    fn on(&self, p: DVec2) -> bool {
        self.drawn.iter().any(|side| to_segment(p, *side) <= RIM_MM)
    }
}

/// Of `edges`, those that go round what is held: a post standing in a box is
/// a wall of its cavity too, and a lid's lip is no nearer for it.
fn around(mut edges: Vec<Vec<DVec2>>, held: &[Segment]) -> Vec<Ring> {
    let mut rings = Vec::new();
    while let Some(first) = edges.pop() {
        let mut joined = vec![first];
        let mut open: Vec<DVec2> = ends(&joined[0]).to_vec();
        while let Some(end) = open.pop() {
            while let Some(i) = edges.iter().position(|edge| ends(edge).iter().any(|p| p.distance(end) <= SAME_POINT_MM)) {
                let edge = edges.swap_remove(i);
                open.extend(ends(&edge));
                joined.push(edge);
            }
        }
        let meets = |p: DVec2| joined.iter().flat_map(|edge| ends(edge)).filter(|q| q.distance(p) <= SAME_POINT_MM).count();
        let closed = joined.iter().flat_map(|edge| ends(edge)).all(|p| meets(p) > 1);
        let drawn: Vec<Segment> = joined.iter().flat_map(|edge| segments(edge)).collect();
        let Some(hull) = Hull::of(drawn.iter().flatten().copied()) else { continue };
        let ring = Ring { drawn, hull, closed };
        // A shaft of the hole's own size is on the wall all round, and what leans on a post from outside is on it in places.
        let (on_it, off_it): (Vec<DVec2>, Vec<DVec2>) = held.iter().map(|[p, _]| *p).partition(|p| ring.on(*p));
        if off_it.iter().any(|p| ring.goes_round(*p)) || (off_it.is_empty() && !on_it.is_empty()) {
            rings.push(ring);
        }
    }
    rings
}

/// How much of the hole what is held takes up, each as if it were filled out.
fn filled(rings: &[Ring], held: &[Segment]) -> f64 {
    let within = held.iter().flatten().copied().filter(|p| rings.iter().any(|ring| ring.goes_round(*p)));
    let of_the_hole: f64 = rings.iter().map(|ring| area(&ring.hull)).sum();
    Hull::of(within).map_or(0.0, |hull| area(&hull)) / of_the_hole
}

fn area(hull: &Hull) -> f64 {
    let next = hull.corners.iter().cycle().skip(1);
    hull.corners.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum::<f64>().abs() / 2.0
}

fn ends(edge: &[DVec2]) -> [DVec2; 2] {
    [edge[0], edge[edge.len() - 1]]
}

/// The point of `wall` furthest from everything in `inside`, how far, and what
/// is nearest to it there. `near` is what of them the walls go round.
fn widest(wall: &[Segment], inside: &[Vec<Segment>], near: &[Vec<Segment>]) -> Option<(f64, [DVec2; 2])> {
    let gap = |p: DVec2| if inside.iter().any(|outline| within(outline, p)) { Some((0.0, p)) } else { gap(p, near) };
    let mut best: Option<(f64, [DVec2; 2], Segment)> = None;
    for &[a, b] in wall {
        let steps = (a.distance(b) / STEP_MM).ceil().max(1.0);
        for k in 0..=steps as usize {
            let at = |k: f64| a.lerp(b, (k / steps).clamp(0.0, 1.0));
            let p = at(k as f64);
            let Some((mm, foot)) = gap(p) else { continue };
            if best.is_none_or(|(most, ..)| mm > most) {
                best = Some((mm, [p, foot], [at(k as f64 - 1.0), at(k as f64 + 1.0)]));
            }
        }
    }
    let (mut mm, mut at, mut between) = best?;
    for _ in 0..CLOSING_IN {
        let thirds = [1.0 / 3.0, 2.0 / 3.0].map(|t| between[0].lerp(between[1], t));
        let gaps = thirds.map(&gap);
        let [Some(one), Some(other)] = gaps else { break };
        let (nearer, keep) = if one.0 >= other.0 { ((one, thirds[0]), [between[0], thirds[1]]) } else { ((other, thirds[1]), [thirds[0], between[1]]) };
        if nearer.0 .0 > mm {
            (mm, at) = (nearer.0 .0, [nearer.1, nearer.0 .1]);
        }
        between = keep;
    }
    Some((mm, at))
}

/// From `p` to the nearest of `near`, wall to wall: past a corner, square to
/// the further of the two sides that meet there and not along the diagonal,
/// so a hole that follows a square shaft 0.2 mm off is 0.2 mm off at its corners.
fn gap(p: DVec2, near: &[Vec<Segment>]) -> Option<(f64, DVec2)> {
    let every = || near.iter().flatten();
    let foot = every().map(|segment| on_segment(p, *segment)).min_by(|a, b| p.distance(*a).total_cmp(&p.distance(*b)))?;
    let square = |[a, b]: &Segment| (*b - *a).normalize().perp_dot(p - foot).abs();
    let corner = every().filter(|side| side.iter().any(|end| end.distance(foot) <= SAME_POINT_MM)).map(square).fold(0.0, f64::max);
    Some((if corner > 0.0 { corner } else { p.distance(foot) }, foot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(points: &[[f64; 2]]) -> Vec<Segment> {
        let around = points.iter().cycle().skip(1);
        points.iter().zip(around).map(|(a, b)| [DVec2::from(*a), DVec2::from(*b)]).collect()
    }

    #[test]
    fn the_gap_at_a_corner_is_the_one_along_its_sides() {
        let shaft = vec![closed(&[[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]])];
        let square = closed(&[[-2.2, -2.2], [2.2, -2.2], [2.2, 2.2], [-2.2, 2.2]]);
        let (mm, _) = widest(&square, &shaft, &shaft).unwrap();
        assert!((mm - 0.2).abs() < 1e-9, "{mm}");
        let wide = closed(&[[-2.2, -2.2], [3.5, -2.2], [3.5, 2.2], [-2.2, 2.2]]);
        let (mm, [on_wall, on_shaft]) = widest(&wide, &shaft, &shaft).unwrap();
        assert!((mm - 1.5).abs() < 1e-9 && on_wall.x == 3.5 && on_shaft.x == 2.0, "{mm} {on_wall} {on_shaft}");
    }

    fn edge(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|p| DVec2::from(*p)).collect()
    }

    /// Round about (0, 0), a quarter from +x to +y, then turned.
    fn quarter(r: f64, center: [f64; 2], turned: f64) -> Vec<DVec2> {
        (0..=16).map(|k| DVec2::from(center) + DVec2::from_angle(turned + f64::from(k) / 16.0 * std::f64::consts::FRAC_PI_2) * r).collect()
    }

    #[test]
    fn a_blunted_corner_is_drawn_out_and_a_round_end_is_not() {
        // A 20 × 10 cap: one corner rounded by 2, one chamfered by 2, two left sharp.
        let cap = [
            edge(&[[10.0, -5.0], [10.0, 3.0]]),
            quarter(2.0, [8.0, 3.0], 0.0),
            edge(&[[8.0, 5.0], [-8.0, 5.0]]),
            edge(&[[-8.0, 5.0], [-10.0, 3.0]]),
            edge(&[[-10.0, 3.0], [-10.0, -5.0]]),
            edge(&[[-10.0, -5.0], [10.0, -5.0]]),
        ];
        let pocket = drawn(&[edge(&[[10.2, -5.2], [10.2, 5.2], [-10.2, 5.2], [-10.2, -5.2], [10.2, -5.2]])]);
        let round_it = |inside: Vec<Segment>| widest(&pocket, &[inside.clone()], &[inside]).unwrap().0;
        assert!((round_it(sharpened(&cap)) - 0.2).abs() < 1e-9);
        assert!(round_it(drawn(&cap)) > 1.0);
        // The round end of a slot joins two sides that run the same way, and a round shaft has none.
        let stadium = [edge(&[[-5.0, -2.0], [5.0, -2.0]]), quarter(2.0, [5.0, 0.0], 0.0), quarter(2.0, [5.0, 0.0], -std::f64::consts::FRAC_PI_2), edge(&[[5.0, 2.0], [-5.0, 2.0]])];
        assert_eq!(sharpened(&stadium), drawn(&stadium));
        // The fillet at the root of a rib, with the material on its other side.
        let root = [edge(&[[-9.0, 0.0], [-3.0, 0.0]]), quarter(1.0, [-3.0, 1.0], -std::f64::consts::FRAC_PI_2), edge(&[[-2.0, 1.0], [-2.0, 6.0]]), edge(&[[-2.0, 6.0], [9.0, 6.0]]), edge(&[[9.0, 6.0], [9.0, -6.0]]), edge(&[[9.0, -6.0], [-9.0, -6.0]]), edge(&[[-9.0, -6.0], [-9.0, 0.0]])];
        assert_eq!(sharpened(&root), drawn(&root));
    }

    #[test]
    fn only_what_goes_round_a_body_is_its_hole() {
        let cavity = edge(&[[-9.0, -9.0], [9.0, -9.0], [9.0, 9.0], [-9.0, 9.0], [-9.0, -9.0]]);
        let post = edge(&[[3.0, 3.0], [5.0, 3.0], [5.0, 5.0], [3.0, 5.0], [3.0, 3.0]]);
        let lip = closed(&[[-8.0, -8.0], [8.0, -8.0], [8.0, 8.0], [-8.0, 8.0]]);
        let rings = around(vec![cavity, post], &lip);
        assert_eq!(rings.len(), 1);
        assert!(rings[0].closed);
        assert!((filled(&rings, &lip) - 256.0 / 324.0).abs() < 1e-9);
    }
}
