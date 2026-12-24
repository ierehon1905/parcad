//! Two alike holes or posts that stand where the body's own mirror would not
//! put them: docs/PERCEPTION.md §38.
//!
//! Read off the measured faces alone. Round faces are alike when their
//! diameter, axis and area agree. A plane square to x, y or z is a mirror of
//! the body when [`MIRROR_PAIRS`] pairs of alike round faces stand exactly
//! across it. A finding is a kind of which exactly two are left without a
//! partner, one on each side. Nothing here says the pair is a mistake: a
//! screw moved round a cable is one too, and only its author knows.

use crate::protocol::{FaceSummary, Unmirrored};

/// Two radii or areas are the same within this share of the larger, plus [`SAME_MM`].
const SAME_SHARE: f64 = 1e-3;
const SAME_MM: f64 = 1e-3;
/// Two places are one within this, mm: a face's centroid is integrated, and
/// the corpus holds it to three decimals.
const PLACE_MM: f64 = 0.01;
/// Two axes are parallel, or an axis lies in a plane, within this sine.
const ALIGNED: f64 = 1e-3;
/// How many exactly mirrored pairs make a plane the body's mirror: one pair
/// is any two holes on a line.
const MIRROR_PAIRS: usize = 2;

/// A cylinder face: a hole's wall or a post's.
struct Round {
    face: usize,
    at: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    area: f64,
}

/// A kind left with two of its members unmirrored about one plane.
struct Found {
    about: usize,
    at_mm: f64,
    mirrored_pairs: usize,
    alike: usize,
    radius: f64,
    pair: [usize; 2],
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_MM + SAME_SHARE * a.abs().max(b.abs())
}

fn parallel(a: [f64; 3], b: [f64; 3]) -> bool {
    let cross = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    cross.iter().map(|c| c * c).sum::<f64>().sqrt() <= ALIGNED
}

fn alike(a: &Round, b: &Round) -> bool {
    same(a.radius, b.radius) && same(a.area, b.area) && parallel(a.axis, b.axis)
}

/// Where the plane square to `about` stands if `a` and `b` are each other's image in it.
fn across(a: [f64; 3], b: [f64; 3], about: usize) -> Option<f64> {
    let level = (0..3).filter(|&k| k != about).all(|k| (a[k] - b[k]).abs() <= PLACE_MM);
    (level && (a[about] - b[about]).abs() > PLACE_MM).then(|| (a[about] + b[about]) / 2.0)
}

/// Whether `b` stands on `a`'s own axis: a counterbore over its hole.
fn coaxial(a: &Round, b: &Round) -> bool {
    let between = [b.at[0] - a.at[0], b.at[1] - a.at[1], b.at[2] - a.at[2]];
    let along: f64 = (0..3).map(|k| between[k] * a.axis[k]).sum();
    parallel(a.axis, b.axis) && (0..3).all(|k| (between[k] - along * a.axis[k]).abs() <= PLACE_MM)
}

/// Whether both places of `pair` are round holes: each stands on the axis of
/// a hole rim, given as (centre, axis, radius), of one of its diameters.
pub fn bored(pair: &Unmirrored, rims: &[([f64; 3], [f64; 3], f64)]) -> bool {
    pair.places.iter().all(|place| {
        rims.iter().any(|(centre, axis, radius)| {
            let off = [place[0] - centre[0], place[1] - centre[1], place[2] - centre[2]];
            let along: f64 = (0..3).map(|k| off[k] * axis[k]).sum();
            pair.diameters_mm.iter().any(|d| same(*d, 2.0 * radius)) && (0..3).all(|k| (off[k] - along * axis[k]).abs() <= PLACE_MM)
        })
    })
}

/// The unmirrored pairs of a built body, each said to be two holes or not.
#[cfg(feature = "kernel")]
pub fn of_body(body: &crate::perceive::Body, faces: &[FaceSummary], first_face: usize) -> Vec<Unmirrored> {
    let mut pairs = unmirrored(body.name, faces, first_face);
    // Rims are read only for a body with a pair to name.
    if !pairs.is_empty() {
        let rims = crate::backend::hole_rims(body.shape).unwrap_or_default();
        let rims: Vec<_> = rims.iter().map(|rim| (rim.centre.to_array(), rim.axis.to_array(), rim.radius)).collect();
        for pair in &mut pairs {
            pair.holes = bored(pair, &rims);
        }
    }
    pairs
}

/// Every pair of alike round faces of one body left unmirrored, each place
/// once: a counterbored hole is one place with two diameters. `first_face`
/// is the body's first face in the part's numbering.
pub fn unmirrored(body: Option<&str>, faces: &[FaceSummary], first_face: usize) -> Vec<Unmirrored> {
    let rounds: Vec<Round> = faces
        .iter()
        .enumerate()
        .filter(|(_, face)| face.surface.kind == "cylinder")
        .filter_map(|(i, face)| {
            Some(Round { face: i, at: face.centroid, axis: face.surface.direction?, radius: face.surface.radius?, area: face.area_mm2 })
        })
        .collect();
    let mut kinds: Vec<Vec<usize>> = Vec::new();
    for (i, round) in rounds.iter().enumerate() {
        match kinds.iter_mut().find(|kind| alike(&rounds[kind[0]], round)) {
            Some(kind) => kind.push(i),
            None => kinds.push(vec![i]),
        }
    }

    let mut found: Vec<Found> = Vec::new();
    for about in 0..3 {
        // A mirror square to this axis keeps a round face's axis only where the axis lies in the plane.
        let lying: Vec<&Vec<usize>> = kinds.iter().filter(|kind| rounds[kind[0]].axis[about].abs() <= ALIGNED).collect();
        let mut mids: Vec<f64> = Vec::new();
        for kind in &lying {
            for (n, &a) in kind.iter().enumerate() {
                mids.extend(kind[n + 1..].iter().filter_map(|&b| across(rounds[a].at, rounds[b].at, about)));
            }
        }
        mids.sort_by(f64::total_cmp);
        let mut planes: Vec<(f64, usize)> = Vec::new();
        for mid in mids {
            match planes.last_mut() {
                Some((at, pairs)) if (mid - *at).abs() <= PLACE_MM => *pairs += 1,
                _ => planes.push((mid, 1)),
            }
        }
        for &(at_mm, mirrored_pairs) in planes.iter().filter(|(_, pairs)| *pairs >= MIRROR_PAIRS) {
            for kind in lying.iter().filter(|kind| kind.len() >= 2) {
                let mut paired = vec![false; kind.len()];
                let mut alone = Vec::new();
                for n in 0..kind.len() {
                    if paired[n] || (rounds[kind[n]].at[about] - at_mm).abs() <= PLACE_MM {
                        continue;
                    }
                    let partner = (n + 1..kind.len()).find(|&m| {
                        !paired[m] && across(rounds[kind[n]].at, rounds[kind[m]].at, about).is_some_and(|mid| (mid - at_mm).abs() <= PLACE_MM)
                    });
                    match partner {
                        Some(m) => paired[m] = true,
                        None => alone.push(kind[n]),
                    }
                }
                let [a, b] = alone[..] else { continue };
                let either_side = (rounds[a].at[about] - at_mm) * (rounds[b].at[about] - at_mm) < 0.0;
                // Two on one level are each other's image in a plane of their own: a row on a pitch, not a pair astray.
                if either_side && across(rounds[a].at, rounds[b].at, about).is_none() {
                    found.push(Found { about, at_mm, mirrored_pairs, alike: kind.len(), radius: rounds[a].radius, pair: [a, b] });
                }
            }
        }
    }

    // One pair may be left over about several planes of a regular row: the plane most pairs agree on is the body's.
    found.sort_by(|a, b| b.mirrored_pairs.cmp(&a.mirrored_pairs).then(rounds[a.pair[0]].face.cmp(&rounds[b.pair[0]].face)));
    let mut places: Vec<(Found, Vec<f64>, Vec<u32>)> = Vec::new();
    for one in found {
        let number = |i: usize| (first_face + rounds[i].face) as u32;
        let here = places.iter_mut().find(|(kept, ..)| {
            (0..2).all(|side| coaxial(&rounds[kept.pair[side]], &rounds[one.pair[side]]))
                || (0..2).all(|side| coaxial(&rounds[kept.pair[side]], &rounds[one.pair[1 - side]]))
        });
        match here {
            Some((kept, diameters, faces)) => {
                if !diameters.iter().any(|d| same(*d, 2.0 * one.radius)) {
                    diameters.push(2.0 * one.radius);
                }
                faces.extend(one.pair.iter().map(|&i| number(i)).filter(|f| !faces.contains(f)).collect::<Vec<_>>());
                kept.alike = kept.alike.max(one.alike);
            }
            None => {
                let (diameters, faces) = (vec![2.0 * one.radius], one.pair.iter().map(|&i| number(i)).collect());
                places.push((one, diameters, faces));
            }
        }
    }
    places
        .into_iter()
        .map(|(one, mut diameters_mm, mut faces)| {
            diameters_mm.sort_by(f64::total_cmp);
            faces.sort_unstable();
            let mut pair = one.pair;
            pair.sort_by(|&a, &b| rounds[a].at[one.about].total_cmp(&rounds[b].at[one.about]));
            Unmirrored {
                body: body.map(str::to_owned),
                diameters_mm,
                axis: rounds[pair[0]].axis,
                alike: one.alike,
                about: one.about,
                at_mm: one.at_mm,
                mirrored_pairs: one.mirrored_pairs,
                places: [rounds[pair[0]].at, rounds[pair[1]].at],
                holes: false,
                faces,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::SurfacePlacement;

    fn hole(x: f64, y: f64, z: f64, radius: f64, deep: f64) -> FaceSummary {
        FaceSummary {
            area_mm2: 2.0 * std::f64::consts::PI * radius * deep,
            centroid: [x, y, z],
            adjacent: Vec::new(),
            surface: SurfacePlacement { kind: "cylinder".into(), direction: Some([0.0, 0.0, 1.0]), radius: Some(radius) },
            body: None,
            tags: Vec::new(),
            made_by: Vec::new(),
            material: None,
        }
    }

    /// The base this was built on: four screws, the back pair mirrored, the front pair moved round a cable and a board.
    fn four_screws(front_right: [f64; 2]) -> Vec<FaceSummary> {
        let mut faces = Vec::new();
        for [x, y] in [[-18.0, 31.84], [18.0, 31.84], [-28.8, 18.55], front_right] {
            faces.push(hole(x, y, 2.75, 1.7, 1.3));
            faces.push(hole(x, y, 0.25, 3.3, 0.5));
        }
        // four feet, mirrored
        for [x, y] in [[-12.1, -60.0], [12.1, -60.0], [-9.5, 35.5], [9.5, 35.5]] {
            faces.push(hole(x, y, 0.25, 4.2, 0.5));
        }
        faces
    }

    #[test]
    fn a_pair_moved_off_its_mirror_place_is_found_once() {
        let found = unmirrored(Some("base"), &four_screws([31.0, 2.193]), 100);
        assert_eq!(found.len(), 1, "{found:?}");
        let one = &found[0];
        assert_eq!((one.about, one.at_mm, one.alike), (0, 0.0, 4));
        assert_eq!(one.diameters_mm, vec![3.4, 6.6]);
        assert_eq!(one.places[0][..2], [-28.8, 18.55]);
        assert_eq!(one.places[1][..2], [31.0, 2.193]);
        assert_eq!(one.faces, vec![104, 105, 106, 107]);
        assert_eq!(one.body.as_deref(), Some("base"));
        // A rim on each place's axis makes them holes; a rim under one of them alone does not.
        let rim = |x: f64, y: f64| ([x, y, 5.0], [0.0, 0.0, 1.0], 1.7);
        assert!(bored(one, &[rim(-28.8, 18.55), rim(31.0, 2.193)]));
        assert!(!bored(one, &[rim(-28.8, 18.55), rim(18.0, 31.84)]));
    }

    #[test]
    fn a_mirrored_part_and_a_part_with_no_mirror_are_silent() {
        assert!(unmirrored(None, &four_screws([28.8, 18.55]), 0).is_empty());
        // Four holes turned about the middle, no two across any plane.
        let turned: Vec<FaceSummary> = [[10.0, 2.0], [-2.0, 10.0], [-10.0, -2.0], [2.0, -10.0]].iter().map(|[x, y]| hole(*x, *y, 0.0, 1.5, 3.0)).collect();
        assert!(unmirrored(None, &turned, 0).is_empty());
    }

    #[test]
    fn a_row_on_a_pitch_is_not_a_pair_astray() {
        // Six holes 14 mm apart mirror about x = 0; about x = 14 the outer two of the far side are left, on one level.
        let mut faces: Vec<FaceSummary> = (0..6).map(|i| hole(-35.0 + 14.0 * i as f64, 0.0, 0.0, 1.5, 3.0)).collect();
        faces.extend([hole(-55.0, 12.0, 8.0, 2.4, 2.0), hole(-55.0, -12.0, 8.0, 2.4, 2.0)]);
        assert!(unmirrored(None, &faces, 0).is_empty());
    }

    #[test]
    fn one_hole_with_nothing_opposite_is_left_to_its_author() {
        let mut faces = four_screws([28.8, 18.55]);
        faces.push(hole(-20.0, 0.0, 2.75, 1.7, 1.3));
        assert!(unmirrored(None, &faces, 0).is_empty());
    }
}
