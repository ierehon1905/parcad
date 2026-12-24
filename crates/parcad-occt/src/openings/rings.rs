//! Openings no face is missing a loop for: through a ball, a cone's tip or
//! the ridge of a roof the mouth runs over several faces, or round the only
//! one. What is left to know such an opening by is its walls, which close
//! round an axis and face it.

use super::section::within;
use super::{regions, stand_all_round, Mouth, Skin, ALONG, STEEPEST_LEAN};
use glam::{DVec2, DVec3};
use opencascade::inspect::EdgeAdjacentFace;
use std::collections::{BTreeSet, HashSet, VecDeque};

/// A wall ring's end is as wide as the ring within this, mm: a hole drilled
/// through the wall leaves a loop there too.
const SAME_REACH_MM: f64 = 0.01;
/// How far off a wall is beside it, mm: past what a sampled rim strays from its curve.
const STEP_OFF_MM: f64 = 2e-3;

/// The open ends of every ring of walls that `mouths` does not already lead into.
pub(super) fn mouths_of_rings(skin: &Skin, mouths: &[Mouth]) -> Vec<Mouth> {
    let region = regions(skin, mouths);
    let mut led_into = vec![false; region.len()];
    for mouth in mouths {
        let of = region[*mouth.walls.first().expect("a mouth has a wall")];
        if region[mouth.host] != of {
            (0..region.len()).filter(|&f| region[f] == of).for_each(|f| led_into[f] = true);
        }
    }
    let mut tried: HashSet<(usize, [i32; 3])> = HashSet::new();
    let mut found = Vec::new();
    for start in (0..region.len()).filter(|&f| !led_into[f]) {
        for axis in ways_along(skin, start) {
            let way = |f: usize| (f, (axis * 1e4).round().as_ivec3().to_array());
            if tried.contains(&way(start)) {
                continue;
            }
            let walls = joined_along(skin, start, axis);
            tried.extend(walls.iter().map(|&f| way(f)));
            found.extend(open_ends(skin, mouths, &walls, axis));
        }
    }
    found
}

/// The directions `face` could be a wall along, each with its largest component positive.
fn ways_along(skin: &Skin, face: usize) -> Vec<DVec3> {
    let surface = &skin.summaries[face].surface;
    let mut ways: Vec<DVec3> = match surface.kind.as_str() {
        "cylinder" => surface.direction.map(DVec3::from).into_iter().collect(),
        "cone" | "sphere" | "torus" => Vec::new(),
        _ => skin.of_face[face].iter().filter_map(|&e| skin.straight(e)).collect(),
    };
    for way in &mut ways {
        let leading = way.to_array().into_iter().fold(0.0_f64, |best, c| if c.abs() > best.abs() { c } else { best });
        *way *= leading.signum();
    }
    ways.retain(|way| skin.is_wall_along(face, *way));
    ways.dedup_by(|a, b| a.cross(*b).length() <= ALONG);
    ways
}

/// The walls along `axis` that meet `start` and each other along it.
fn joined_along(skin: &Skin, start: usize, axis: DVec3) -> BTreeSet<usize> {
    let mut walls = BTreeSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(f) = queue.pop_front() {
        for &e in skin.of_face[f].iter().filter(|&&e| runs(skin, e, axis)) {
            if let Some(g) = skin.other(e, f).filter(|&g| skin.is_wall_along(g, axis)) {
                if walls.insert(g) {
                    queue.push_back(g);
                }
            }
        }
    }
    walls
}

fn runs(skin: &Skin, edge: usize, axis: DVec3) -> bool {
    skin.straight(edge).is_some_and(|d| d.cross(axis).length() <= ALONG)
}

/// The ends `walls` open by, where they close round `axis` and face it, less
/// those a mouth already stands for.
fn open_ends(skin: &Skin, mouths: &[Mouth], walls: &BTreeSet<usize>, axis: DVec3) -> Vec<Mouth> {
    let edges: BTreeSet<usize> = walls.iter().flat_map(|&f| skin.of_face[f].iter().copied()).collect();
    let (sides, caps): (Vec<usize>, Vec<usize>) = edges.into_iter().partition(|&e| runs(skin, e, axis));
    // A seam has one face; any other side has a second, a wall of the ring too.
    if sides.iter().any(|&e| skin.of_edge[e].iter().any(|f| !walls.contains(f))) {
        return Vec::new();
    }
    let (u, v) = axis.any_orthonormal_pair();
    let flat = |p: DVec3| DVec2::new(p.dot(u), p.dot(v));
    let reach = |edges: &[usize]| {
        let points = edges.iter().flat_map(|&e| skin.points(e)).map(|p| flat(*p));
        points.fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(p), hi.max(p)))
    };
    let whole = reach(&caps);
    if (whole.1 - whole.0).min_element() <= SAME_REACH_MM {
        return Vec::new();
    }
    // A step off every edge, the way its wall faces, is into an opening. The longest first: it
    // settles a gear's teeth, and each costs an integral along its edge.
    let faces_in = |end: &[usize]| {
        let outline = skin.drawn(end.iter().copied(), flat);
        let length = |e: usize| skin.points(e).windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
        let mut edges: Vec<(usize, f64)> = end.iter().map(|&e| (e, length(e))).filter(|(_, length)| *length > 4.0 * STEP_OFF_MM).collect();
        edges.sort_by(|a, b| b.1.total_cmp(&a.1));
        let into = |side: &EdgeAdjacentFace| within(&outline, flat(side.at + side.normal * STEP_OFF_MM));
        edges.iter().all(|&(e, _)| skin.beside(e).iter().filter(|side| walls.contains(&side.face)).all(into))
    };
    let known: HashSet<usize> = mouths.iter().flat_map(|m| m.edges.iter().copied()).collect();
    let mut ends = skin.joined(caps.into_iter());
    ends.retain(|end| {
        let (lo, hi) = reach(end);
        lo.distance(whole.0).max(hi.distance(whole.1)) <= SAME_REACH_MM && !end.iter().any(|e| known.contains(e)) && faces_in(end)
    });
    // A floor and the one wall that leaves it along an edge close nothing.
    if ends.is_empty() || !stand_all_round(skin, &walls.iter().copied().collect::<Vec<_>>(), axis) {
        return Vec::new();
    }
    ends.into_iter()
        .filter_map(|end| skin.mouth(end, |f| walls.contains(&f)))
        .filter(|end| end.out.dot(axis).abs() >= STEEPEST_LEAN)
        .filter(|end| !leads_to_a_mouth(skin, mouths, &known, walls, end))
        .collect()
}

/// Whether what is past `end` comes out by one of `mouths`: a chamfer or a
/// wider bore above these walls, part of the opening that mouth is.
fn leads_to_a_mouth(skin: &Skin, mouths: &[Mouth], known: &HashSet<usize>, walls: &BTreeSet<usize>, end: &Mouth) -> bool {
    let mut past = BTreeSet::from([end.host]);
    let mut queue = VecDeque::from([end.host]);
    while let Some(f) = queue.pop_front() {
        for &e in skin.of_face[f].iter().filter(|e| !known.contains(e) && !end.edges.contains(e)) {
            if let Some(g) = skin.other(e, f).filter(|g| !walls.contains(g)) {
                if past.insert(g) {
                    queue.push_back(g);
                }
            }
        }
    }
    mouths.iter().any(|mouth| !past.contains(&mouth.host) && mouth.walls.iter().any(|f| past.contains(f)))
}
