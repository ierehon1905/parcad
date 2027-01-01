//! How loosely a body stands in a hole of another: the widest gap between the
//! hole's walls and what stands in it. A `clear` check reads the least one,
//! which a hole of any wrong shape keeps as long as it is wide enough.
//! docs/PERCEPTION.md §55.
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
use opencascade::primitives::{BooleanShape, Shape};
use opencascade::surfacing::plane_face;
use crate::protocol::{OpeningMeasure, FITS_FROM};
use crate::threads::map_with;
use std::collections::BTreeMap;

const CUTS: usize = BESIDE_IT * BESIDE_IT;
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
/// Two steps of one hole end this near one another, mm: past the digits a depth is kept to.
const STEPS_MEET_MM: f64 = 0.01;
/// Past what it cuts a sheet reaches this far, mm.
const PAST_THE_BODY_MM: f64 = 1.0;
/// A body is thinner somewhere than where it fits, where it takes up less of the hole than this share of the most it does.
const THINNER: f64 = 0.5;

/// The widest gap round a body in a hole.
#[derive(Clone, Copy)]
pub(super) struct Loosest {
    pub mm: f64,
    /// A point of the hole's wall, then the nearest of what stands in it.
    pub at: [DVec3; 2],
    /// How much of the hole the body takes up, as a share of its section, and in mm².
    pub fills: f64,
    takes_up: f64,
}

/// The kernel did not cut the hole, or what stands there, at every height.
pub(super) struct Uncut;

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
    fn is_in_line_with(&self, other: &Bore, axis: DVec3) -> bool {
        (self.center - other.center).cross(axis).length() < self.bar.min(other.bar) / 2.0
    }

    fn meets(&self, (low, high): (DVec3, DVec3), along: DVec3) -> bool {
        let half = along * self.depth / 2.0 + DVec3::splat(self.widest / 2.0);
        low.cmple(self.center + half).all() && high.cmpge(self.center - half).all()
    }
}

/// One hole, or the steps of one: a counterbore and its bore. The two lugs of
/// a clevis are two holes, since a good one says nothing of the other.
pub(super) struct InLine {
    bores: Vec<Bore>,
    axis: DVec3,
}

/// The edges of a cut that run on into one another.
#[derive(Clone)]
struct Outline {
    edges: Vec<Vec<DVec2>>,
    low: DVec2,
    high: DVec2,
}

/// One direction holes run in, and the plane square to it.
struct Square {
    axis: DVec3,
    across: (DVec3, DVec3),
}

impl Square {
    fn to(axis: DVec3) -> Self {
        Self { axis, across: axis.any_orthonormal_pair() }
    }

    fn flat(&self, p: DVec3) -> DVec2 {
        DVec2::new(p.dot(self.across.0), p.dot(self.across.1))
    }

    fn placed(&self, p: DVec2, height: f64) -> DVec3 {
        self.axis * height + self.across.0 * p.x + self.across.1 * p.y
    }
}

/// What a thread cuts: copies of its own, since a cut widens tolerances on what it cuts.
#[derive(Default)]
struct Copies(BTreeMap<Cut, Option<(Shape, (DVec3, DVec3))>>);

/// A body by its place among the part's, or the walls of a hole by its place in the fit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cut {
    Body(usize),
    Walls(usize),
}

impl Copies {
    /// The outlines of `shape` at a height; none where the kernel gives no cut.
    /// The sheet is wider than all of it: an outline that ran off its edge would
    /// stay open, and what lies inside is told by the outlines round it.
    fn outlines(&mut self, of: Cut, shape: &Shape, square: &Square, height: f64) -> Option<Vec<Outline>> {
        let copied = || shape.bare_copy().ok().and_then(|copy| copy.bounds_enclosing().map(|bounds| (copy, bounds)));
        let (shape, (low, high)) = self.0.entry(of).or_insert_with(copied).as_ref()?;
        let center = (*low + *high) / 2.0;
        let on_axis = center + square.axis * (height - center.dot(square.axis));
        let sheet = plane_face(on_axis, square.axis, low.distance(*high) / 2.0 + PAST_THE_BODY_MM).ok()?;
        Some(outlines(edges(&BooleanShape::section(&sheet, shape)?, |p| square.flat(p))))
    }
}

/// A hole that a body comes into.
pub(super) struct Hole {
    pub line: InLine,
    /// The hole's own faces.
    pub walls: Shape,
    /// Whatever else may stand there, by its place among the part's bodies: a key let into its keyway.
    pub beside: Vec<usize>,
}

/// A body and the holes of another it comes into.
pub(super) struct Fit<'a> {
    pub shapes: &'a [&'a Shape],
    /// The body's place among them, and its own box.
    pub held: usize,
    pub bounds: (DVec3, DVec3),
    pub holes: &'a [Hole],
}

// A shape is only copied from more than one thread: every cut is made on a thread's own.
unsafe impl Sync for Fit<'_> {}

/// Every hole cut at one height: two hundred holes of one plate are cut by one sheet.
struct Level {
    square: usize,
    height: f64,
    /// Each by its place, with which of its own cuts this is.
    holes: Vec<(usize, usize)>,
}

/// What one cut says of one hole.
enum Read {
    Uncut,
    /// Nothing of the body at that height.
    Empty,
    /// It stands beside the hole there.
    Beside,
    Gap(Loosest),
}

impl Fit<'_> {
    /// The widest gap round the body in each hole; none where it does not stand in it.
    pub fn loosest(&self, one_at_a_time: bool) -> Vec<Result<Option<Loosest>, Uncut>> {
        let mut squares: Vec<Square> = Vec::new();
        let mut square_to = |axis: DVec3| {
            squares.iter().position(|square| square.axis.cross(axis).length() <= ALONG).unwrap_or_else(|| {
                squares.push(Square::to(axis));
                squares.len() - 1
            })
        };
        let of: Vec<usize> = self.holes.iter().map(|hole| square_to(hole.line.axis)).collect();
        let heights: Vec<Vec<f64>> = self.holes.iter().zip(&of).map(|(hole, &at)| hole.line.heights(squares[at].axis, self.bounds)).collect();
        let mut read: Vec<Vec<(usize, Read)>> = heights.iter().map(|_| Vec::new()).collect();
        for cuts in [0..BESIDE_IT, BESIDE_IT..CUTS] {
            let mut levels: BTreeMap<(usize, i64), Level> = BTreeMap::new();
            for (hole, heights) in heights.iter().enumerate() {
                if cuts.start > 0 && read[hole].iter().all(|(_, read)| matches!(read, Read::Beside)) {
                    continue;
                }
                for (k, &height) in heights.iter().enumerate().filter(|(k, _)| cuts.contains(k)) {
                    let at = (of[hole], (height / SAME_POINT_MM).round() as i64);
                    levels.entry(at).or_insert(Level { square: of[hole], height, holes: Vec::new() }).holes.push((hole, k));
                }
            }
            let levels: Vec<Level> = levels.into_values().collect();
            let cut = |copies: &mut Copies, level: &Level| self.read(copies, &squares[level.square], level);
            let done: Vec<Vec<Read>> = if one_at_a_time {
                let mut copies = Copies::default();
                levels.iter().map(|level| cut(&mut copies, level)).collect()
            } else {
                map_with(&levels, Copies::default, cut)
            };
            for (level, done) in levels.iter().zip(done) {
                level.holes.iter().zip(done).for_each(|(&(hole, k), one)| read[hole].push((k, one)));
            }
        }
        read.into_iter().map(answer).collect()
    }

    fn read(&self, copies: &mut Copies, square: &Square, level: &Level) -> Vec<Read> {
        let mut whole: BTreeMap<usize, Option<Vec<Outline>>> = BTreeMap::new();
        let mut cut = |copies: &mut Copies, body: usize, line: &InLine| -> Option<Vec<Outline>> {
            let whole = whole.entry(body).or_insert_with(|| copies.outlines(Cut::Body(body), self.shapes[body], square, level.height));
            Some(whole.as_ref()?.iter().filter(|outline| line.is_near(outline, square)).cloned().collect())
        };
        let mut read = |&(at, _): &(usize, usize)| {
            let hole = &self.holes[at];
            let Some(held) = cut(copies, self.held, &hole.line) else { return Read::Uncut };
            let held_edges = every_edge(&held);
            let held_there = drawn(&held_edges);
            if held_there.is_empty() {
                return Read::Empty;
            }
            // A key that is not seen would leave its keyway open.
            let beside = hole.beside.iter().map(|&other| cut(copies, other, &hole.line)).collect::<Option<Vec<_>>>();
            let walls = copies.outlines(Cut::Walls(at), &hole.walls, square, level.height);
            let (Some(beside), Some(walls)) = (beside, walls) else { return Read::Uncut };
            let rings = around(walls, &held_there);
            if rings.is_empty() {
                return Read::Beside;
            }
            let takes_up = taken_up(&rings, &held);
            let fills = takes_up / rings.iter().map(|ring| area(&ring.hull)).sum::<f64>();
            let held_in: Vec<DVec2> = held_there.iter().map(|[p, _]| *p).filter(|p| rings.iter().any(|ring| ring.goes_round(*p))).collect();
            let mut inside = vec![sharpened(&held_edges)];
            // A bushing round the shaft is another fit: what it leaves of this one is not filled by it.
            inside.extend(beside.iter().filter(|other| !is_round_all(other, &held_in)).map(|other| sharpened(&every_edge(other))));
            // Of a body that is both in the hole and round it, what is round it is no nearer to the wall.
            let mut near = inside.clone();
            near.iter_mut().for_each(|outline| outline.retain(|side| side.iter().any(|p| rings.iter().any(|ring| ring.goes_round(*p)))));
            let wall: Vec<Segment> = rings.iter().flat_map(|ring| ring.drawn.iter().copied()).collect();
            widest(&wall, &inside, &near).map_or(Read::Empty, |(mm, at)| Read::Gap(Loosest { mm, at: at.map(|p| square.placed(p, level.height)), fills, takes_up }))
        };
        level.holes.iter().map(&mut read).collect()
    }
}

/// What the cuts of one hole come to: the middle one of those where the body fits.
fn answer(mut read: Vec<(usize, Read)>) -> Result<Option<Loosest>, Uncut> {
    read.sort_by_key(|(k, _)| *k);
    let mut cuts: Vec<Loosest> = Vec::new();
    let mut missed = 0;
    let mut is_cut = true;
    for (_, read) in read {
        match read {
            Read::Uncut => is_cut = false,
            Read::Empty => {}
            Read::Beside => {
                missed += 1;
                if cuts.is_empty() && missed == BESIDE_IT {
                    return Ok(None);
                }
            }
            Read::Gap(loosest) => cuts.push(loosest),
        }
    }
    // Where it was not cut it may be widest.
    if !is_cut {
        return Err(Uncut);
    }
    if cuts.is_empty() {
        return Ok(None);
    }
    // A lid fits by its lip, and its posts reach further down than that.
    let most = cuts.iter().map(|cut| cut.takes_up).fold(0.0, f64::max);
    cuts.retain(|cut| cut.fills >= FITS_FROM || cut.takes_up >= THINNER * most);
    cuts.sort_by(|a, b| a.mm.total_cmp(&b.mm));
    Ok(Some(cuts[(cuts.len() - 1) / 2]))
}

impl InLine {
    /// Of `openings`, those listed in `own`, with the ones that open into
    /// one another in one line taken as one.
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
            let goes_on = |other: &Bore| {
                let between = (bore.center - other.center).dot(axis).abs();
                bore.is_in_line_with(other, axis) && between <= (bore.depth + other.depth) / 2.0 + STEPS_MEET_MM
            };
            let (steps, apart): (Vec<Self>, Vec<Self>) =
                lines.into_iter().partition(|line| line.axis.cross(axis).length() <= ALONG && line.bores.iter().any(goes_on));
            lines = apart;
            lines.push(Self { bores: steps.into_iter().flat_map(|line| line.bores).chain([bore]).collect(), axis });
        }
        lines
    }

    /// Whether the two look through one another, as the lugs of a clevis do.
    pub fn is_in_line_with(&self, other: &InLine) -> bool {
        let one_axis = self.axis.cross(other.axis).length() <= ALONG;
        one_axis && self.bores.iter().any(|bore| other.bores.iter().any(|next| bore.is_in_line_with(next, self.axis)))
    }

    pub fn openings(&self) -> impl Iterator<Item = usize> + '_ {
        self.bores.iter().map(|bore| bore.opening)
    }

    /// Only the openings a body of those bounds comes into; none where it comes into no one of them.
    pub fn reached_by(mut self, bounds: (DVec3, DVec3)) -> Option<Self> {
        let along = self.axis.abs();
        self.bores.retain(|bore| bore.meets(bounds, along));
        (!self.bores.is_empty()).then_some(self)
    }

    /// Whether a body of those bounds may stand in one of them too.
    pub fn has_in_reach(&self, bounds: (DVec3, DVec3)) -> bool {
        self.bores.iter().any(|bore| bore.meets(bounds, self.axis.abs()))
    }

    /// Where along `axis` to cut: evenly over the lengths a body of those bounds reaches into, the first few of them
    /// spread over the whole.
    fn heights(&self, axis: DVec3, (low, high): (DVec3, DVec3)) -> Vec<f64> {
        let middle = ((low + high) / 2.0).dot(axis);
        let half = ((high - low) / 2.0).dot(axis.abs());
        let lengths: Vec<(f64, f64)> = self
            .bores
            .iter()
            .map(|bore| (bore.center.dot(axis), bore.depth / 2.0))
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
        let spread = |k: usize| k % BESIDE_IT * BESIDE_IT + k / BESIDE_IT;
        (0..CUTS).map(spread).filter_map(|k| along((k as f64 + CUT_AT) / CUTS as f64 * whole)).collect()
    }

    /// Whether any of an outline may lie in the hole.
    fn is_near(&self, outline: &Outline, square: &Square) -> bool {
        self.bores.iter().any(|bore| {
            let center = square.flat(bore.center);
            let half = DVec2::splat(bore.widest / 2.0 + SAME_POINT_MM);
            outline.low.cmple(center + half).all() && outline.high.cmpge(center - half).all()
        })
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

/// `edges` sorted into those that run on into one another.
fn outlines(mut edges: Vec<Vec<DVec2>>) -> Vec<Outline> {
    let mut outlines = Vec::new();
    while let Some(first) = edges.pop() {
        let mut open: Vec<DVec2> = ends(&first).to_vec();
        let mut joined = vec![first];
        while let Some(end) = open.pop() {
            while let Some(i) = edges.iter().position(|edge| ends(edge).iter().any(|p| p.distance(end) <= SAME_POINT_MM)) {
                let edge = edges.swap_remove(i);
                open.extend(ends(&edge));
                joined.push(edge);
            }
        }
        let every = || joined.iter().flatten().copied();
        let low = every().fold(DVec2::splat(f64::INFINITY), DVec2::min);
        let high = every().fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max);
        outlines.push(Outline { edges: joined, low, high });
    }
    outlines
}

fn every_edge(outlines: &[Outline]) -> Vec<Vec<DVec2>> {
    outlines.iter().flat_map(|outline| outline.edges.iter().cloned()).collect()
}

/// Whether one of `outlines` runs round every one of `points`.
fn is_round_all(outlines: &[Outline], points: &[DVec2]) -> bool {
    outlines.iter().any(|outline| {
        let sides = drawn(&outline.edges);
        !points.is_empty() && points.iter().all(|p| within(&sides, *p) || sides.iter().any(|side| to_segment(*p, *side) <= RIM_MM))
    })
}

/// Of `outlines`, those that go round what is held: a post standing in a box is
/// a wall of its cavity too, and a lid's lip is no nearer for it.
fn around(outlines: Vec<Outline>, held: &[Segment]) -> Vec<Ring> {
    let mut rings = Vec::new();
    for Outline { edges, .. } in outlines {
        let meets = |p: DVec2| edges.iter().flat_map(|edge| ends(edge)).filter(|q| q.distance(p) <= SAME_POINT_MM).count();
        let closed = edges.iter().flat_map(|edge| ends(edge)).all(|p| meets(p) > 1);
        let drawn = drawn(&edges);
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

/// How much of the hole what is held takes up, mm², each outline of it as if it were
/// filled out: a hollow lip is as good as a whole one, four posts are four posts.
fn taken_up(rings: &[Ring], held: &[Outline]) -> f64 {
    let in_it = |outline: &Outline| Hull::of(outline.edges.iter().flatten().copied().filter(|p| rings.iter().any(|ring| ring.goes_round(*p))));
    let mut hulls: Vec<Hull> = held.iter().filter_map(in_it).collect();
    hulls.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let mut apart: Vec<Hull> = Vec::new();
    for hull in hulls {
        if !apart.iter().any(|larger| hull.corners.iter().all(|p| larger.past(*p) <= 0.0)) {
            apart.push(hull);
        }
    }
    apart.iter().map(area).sum()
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
        let rings = around(outlines(vec![cavity, post]), &lip);
        assert_eq!(rings.len(), 1);
        assert!(rings[0].closed);
        let square = |half: f64, x: f64| edge(&[[x - half, -half], [x + half, -half], [x + half, half], [x - half, half], [x - half, -half]]);
        assert!((taken_up(&rings, &outlines(vec![square(8.0, 0.0), square(7.0, 0.0)])) - 256.0).abs() < 1e-9, "hollow");
        assert!((taken_up(&rings, &outlines(vec![square(1.0, -7.0), square(1.0, 7.0)])) - 8.0).abs() < 1e-9, "two posts");
    }

    #[test]
    fn a_bushing_goes_round_the_shaft_and_a_key_does_not() {
        let whole = |r: f64| [0.0, 1.0, 2.0, 3.0].map(|k| quarter(r, [0.0, 0.0], k * std::f64::consts::FRAC_PI_2)).to_vec();
        let shaft: Vec<DVec2> = whole(5.0).concat();
        assert!(is_round_all(&outlines([whole(5.1), whole(6.0)].concat()), &shaft));
        let key = edge(&[[-1.5, 4.0], [1.5, 4.0], [1.5, 6.5], [-1.5, 6.5], [-1.5, 4.0]]);
        assert!(!is_round_all(&outlines(vec![key]), &shaft));
    }

    #[test]
    fn a_counterbore_is_a_step_of_its_bore_and_a_second_lug_is_another_hole() {
        let opening = |center: f64, depth_mm: f64, wide: f64| OpeningMeasure {
            body: None,
            tags: Vec::new(),
            faces: Vec::new(),
            across_mm: [wide, wide],
            bar_mm: wide,
            bar_is_least: false,
            round: true,
            depth_mm,
            through: true,
            axis: [0.0, 0.0, 1.0],
            center: [0.0, 0.0, center],
            holds: Vec::new(),
        };
        // Listed with the middle step last: it joins the two that do not meet.
        let stepped = [opening(1.0, 2.0, 9.0), opening(9.0, 2.0, 9.0), opening(5.0, 6.0, 5.0)];
        assert_eq!(InLine::of(&stepped, &[0, 1, 2]).len(), 1);
        let clevis = [opening(4.0, 8.0, 5.2), opening(17.0, 6.0, 7.0)];
        let lugs = InLine::of(&clevis, &[0, 1]);
        assert_eq!(lugs.len(), 2);
        assert!(lugs[0].is_in_line_with(&lugs[1]));
    }
}
