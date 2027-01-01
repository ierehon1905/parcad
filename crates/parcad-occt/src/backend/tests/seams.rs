//! The gap along a seam's line, stepped on many widths of cut face and of part.

use super::*;
use parcad_core::seam::Seam;

fn ready(name: &str) -> Seam {
    let all: serde_json::Value = serde_json::from_str(include_str!("../../../../../eval/seams.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

/// A hand-drawn hook: one half curls round the other.
fn hook() -> Seam {
    let through = [[-1, 14], [1, 7], [8, 4], [14, 7], [19, 2], [17, -6], [10, -10], [4, -13], [0, -18]];
    serde_json::from_value(serde_json::json!({ "line": [[1, 25], { "spline": through }, [2, -25]], "gap": 0.2 })).unwrap()
}

#[test]
fn a_seam_takes_its_gap_on_a_part_far_wider_than_the_cut() {
    let flat = |[x, y]: [f64; 2]| DVec3::new(x, y, 0.0);
    let refused_once = [10.274, 12.411, 18.822, 25.233, 60.0];
    for (name, seam) in [("puzzle", ready("puzzle")), ("dovetail", ready("dovetail")), ("hook", hook())] {
        for half in refused_once {
            for (beside, below) in [(half, 30.0), (half + 60.0, 57.3), (half + 150.0, 200.0)] {
                let region = seam.region(&[[-half, half]], beside, below).unwrap();
                let what = format!("{name} on a face {:.1} mm across, {beside:.0} mm beside", 2.0 * half);
                let stepped = stepped_seam_wire(&region.under_with_gap.unwrap(), flat).unwrap_or_else(|e| panic!("{what}: {e:#}"));
                let (volume, _) = Shape::from(Face::from_wire(&stepped).extrude(DVec3::Z)).volume_by_spans(1e-6).unwrap();
                // The gap is a band 0.2 mm wide along a line that runs the whole way across the part.
                let taken = region.under.area.abs() - volume.abs();
                let straight_across = 0.2 * 2.0 * beside;
                assert!(taken > straight_across && taken < 3.0 * straight_across + 20.0, "{what}: {taken} mm² taken");
            }
        }
    }
}

/// Four places are equally good on a square, so only a shape measured once gives both halves the same ones.
#[test]
fn pins_stand_in_the_same_places_in_a_half_drawn_elsewhere() {
    let half = |moved: [f64; 3]| {
        let doc: Doc = serde_json::from_value(serde_json::json!({
            "units": "mm", "root": 2,
            "nodes": [
                { "op": "cuboid", "size": { "x": 40.0, "y": 40.0, "z": 120.0 } },
                { "op": "split_at", "child": 0, "level": 0.0, "over": true,
                  "pins": { "count": 3, "gap": 0.2, "lying": { "x": 0.0, "y": 1.0, "z": 0.0 } } },
                { "op": "translate", "child": 1, "by": { "x": moved[0], "y": moved[1], "z": moved[2] } },
            ],
        }))
        .unwrap();
        build(&doc).unwrap()
    };
    let as_cut = half([0.0; 3]);
    let whole = as_cut.signed_volume().abs();
    for moved in [[0.0, 0.0, 90.0], [61.37, -13.13, 7.7]] {
        let back = half(moved).translated(-DVec3::from(moved));
        let shared = BooleanShape::common(&as_cut, &back).shape.signed_volume().abs();
        assert!((shared - whole).abs() < 1e-3 * whole.sqrt(), "moved by {moved:?}: {shared} of {whole} mm³ alike");
    }
}

/// A ring's round walls stepped in by the gap leave one volume wherever the ring stands.
#[test]
fn a_rounded_ring_is_stepped_in_the_same_wherever_it_stands() {
    let stepped = |[x, y, z]: [f64; 3]| {
        let doc: Doc = serde_json::from_value(serde_json::json!({
            "units": "mm", "root": 5,
            "nodes": [
                { "op": "cylinder", "r": 26.0, "h": 3.0 },
                { "op": "cylinder", "r": 21.0, "h": 5.0 },
                { "op": "difference", "base": 0, "tools": [1], "blend": 0.0 },
                { "op": "translate", "child": 2, "by": { "x": x, "y": y, "z": z } },
                { "op": "fillet", "child": 3, "radius": 0.8, "selector": ">Z" },
                { "op": "step_in", "child": 4, "gap": 0.2 },
            ],
        }))
        .unwrap();
        build(&doc).map(|ring| ring.signed_volume().abs()).unwrap_or_else(|e| panic!("at {x}, {y}, {z}: {e:#}"))
    };
    // Rings of radius r as tall as the rounded top leaves them, by Simpson's rule on the exact profile.
    let height = |r: f64| 2.2 + (0.64 - (r - r.clamp(21.8, 25.2)).powi(2)).sqrt();
    let area = |from: f64, to: f64| {
        let step = (to - from) / 1000.0;
        let ring = |i: usize| (from + step * i as f64) * height(from + step * i as f64);
        let weight = |i: usize| if i == 0 || i == 1000 { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
        2.0 * std::f64::consts::PI * step / 3.0 * (0..=1000).map(|i| weight(i) * ring(i)).sum::<f64>()
    };
    let expected = area(21.2, 21.8) + area(21.8, 25.2) + area(25.2, 25.8);
    let places = (0..24).map(|i| i as f64).map(|i| [(i * 7.919) % 60.0 - 30.0, (i * 13.337) % 60.0 - 30.0, (i * 3.331) % 18.0 - 9.0]);
    for at in places {
        let volume = stepped(at);
        assert!((volume - expected).abs() < 1e-6 * expected, "at {at:?}: {volume} mm³ where the profile gives {expected}");
    }
}
