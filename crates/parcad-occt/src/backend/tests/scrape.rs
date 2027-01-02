//! Which cutters of a hole helper are refused as a scrape, and which are left alone.

use super::*;
use serde_json::{json, Value};

/// A 60 × 50 × 12 plate centred on the origin, or another block, less each list of tools in turn.
struct Part {
    nodes: Vec<Value>,
    root: usize,
}

impl Part {
    fn block(x: f64, y: f64, z: f64) -> Self {
        Self { nodes: vec![json!({"op": "cuboid", "size": {"x": x, "y": y, "z": z}})], root: 0 }
    }

    fn plate() -> Self {
        Self::block(60.0, 50.0, 12.0)
    }

    fn add(&mut self, node: Value) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn at(&mut self, child: usize, x: f64, y: f64, z: f64) -> usize {
        self.add(json!({"op": "translate", "child": child, "by": {"x": x, "y": y, "z": z}}))
    }

    fn turned(&mut self, child: usize, axis: [f64; 3], degrees: f64) -> usize {
        self.add(json!({"op": "rotate", "child": child, "axis": {"x": axis[0], "y": axis[1], "z": axis[2]}, "degrees": degrees}))
    }

    /// `holeFor` as the DSL draws it: it enters at z = 0 and cuts down.
    fn hole(&mut self, diameter: f64, depth: f64, through: bool) -> usize {
        let length = depth + if through { 1.0 } else { 0.5 };
        let cutter = self.add(json!({"op": "cylinder", "r": diameter / 2.0, "h": length,
            "hole_cutter": {"call": format!("holeFor(\"Ø{diameter}\", {depth})"), "overshoot": 0.5}}));
        self.at(cutter, 0.0, 0.0, 0.5 - length / 2.0)
    }

    /// `countersink(head)` at 90° as the DSL draws it.
    fn countersink(&mut self, head: f64) -> usize {
        let (wide, deep) = (head / 2.0 + 0.5, head / 2.0 + 0.5);
        let cutter = self.add(json!({"op": "revolve", "profile": [[0.0, -deep / 2.0], [wide, deep / 2.0], [0.0, deep / 2.0]],
            "hole_cutter": {"call": format!("countersink({head})"), "overshoot": 0.5}}));
        self.at(cutter, 0.0, 0.0, 0.5 - deep / 2.0)
    }

    fn cylinder(&mut self, diameter: f64, z0: f64, z1: f64) -> usize {
        let drawn = self.add(json!({"op": "cylinder", "r": diameter / 2.0, "h": z1 - z0}));
        self.at(drawn, 0.0, 0.0, (z0 + z1) / 2.0)
    }

    fn cut(mut self, tools: &[usize]) -> Self {
        self.root = self.add(json!({"op": "difference", "base": self.root, "tools": tools, "blend": 0}));
        self
    }

    fn built(&self) -> Result<f64, String> {
        let doc = graph(json!({"units": "mm", "root": self.root, "nodes": self.nodes}));
        build(&doc).map(|shape| shape.signed_volume()).map_err(|e| e.to_string())
    }

    fn refused(&self, says: &[&str]) {
        let error = self.built().expect_err("a cutter that only scraped the face must be refused");
        for words in says.iter().chain(&["made a scrape where a hole was meant", ".rotate(\"x\", 180).at("]) {
            assert!(error.contains(words), "no {words:?} in: {error}");
        }
    }

    fn holds(&self, volume: f64) {
        let got = self.built().unwrap();
        assert!((got - volume).abs() < 1e-3, "{got}, not {volume}");
    }
}

const PLATE: f64 = 36000.0;

fn bore(diameter: f64, depth: f64) -> f64 {
    std::f64::consts::PI * diameter * diameter / 4.0 * depth
}

#[test]
fn a_hole_helper_left_unturned_on_the_face_below_is_refused_and_turned_over_it_cuts() {
    let mut part = Part::plate();
    let hole = part.hole(6.6, 12.0, true);
    let placed = part.at(hole, 20.0, 10.0, -6.0);
    part.cut(&[placed]).refused(&["holeFor(\"Ø6.6\", 12) at [20.00, 10.00, -6.00]", "towards -z", "only the 0.5 mm"]);

    let mut part = Part::plate();
    let hole = part.hole(6.6, 12.0, true);
    let turned = part.turned(hole, [1.0, 0.0, 0.0], 180.0);
    let placed = part.at(turned, 20.0, 10.0, -6.0);
    part.cut(&[placed]).holds(PLATE - bore(6.6, 12.0));
}

/// The scrape is gone from the finished part and the hole with it, whichever cut comes first.
#[test]
fn a_scrape_a_recess_swallows_is_refused() {
    for together in [true, false] {
        let mut part = Part::plate();
        let hole = part.hole(6.6, 12.0, true);
        let hole = part.at(hole, 0.0, 0.0, -6.0);
        let recess = part.cylinder(11.0, -7.0, 0.0);
        let part = if together { part.cut(&[recess, hole]) } else { part.cut(&[hole]).cut(&[recess]) };
        part.refused(&["at [0.00, 0.00, -6.00]"]);
    }
}

#[test]
fn a_countersink_below_is_refused_over_a_hole_already_through_and_every_one_is_named() {
    for together in [true, false] {
        let mut part = Part::plate();
        let hole = part.cylinder(6.6, -7.0, 7.0);
        let sink = part.countersink(13.44);
        let sink = part.at(sink, 0.0, 0.0, -6.0);
        let part = if together { part.cut(&[hole, sink]) } else { part.cut(&[hole]).cut(&[sink]) };
        part.refused(&["countersink(13.44) at [0.00, 0.00, -6.00]"]);
    }

    let mut part = Part::plate();
    let sink = part.countersink(8.0);
    let pair = [part.at(sink, -20.0, 0.0, -6.0), part.at(sink, 20.0, 0.0, -6.0)];
    let both = part.add(json!({"op": "union", "children": pair, "blend": 0}));
    part.cut(&[both]).refused(&["countersink(8) at [-20.00, 0.00, -6.00], countersink(8) at [20.00, 0.00, -6.00]"]);
}

/// A cutter turned onto its side, mirrored or scaled is followed to where it lies.
#[test]
fn a_cutter_is_followed_through_what_places_it() {
    let side = |x: f64| {
        let mut part = Part::plate();
        let hole = part.hole(4.0, 10.0, false);
        let turned = part.turned(hole, [0.0, 1.0, 0.0], 90.0);
        let placed = part.at(turned, x, 0.0, 0.0);
        part.cut(&[placed])
    };
    side(30.0).holds(PLATE - bore(4.0, 10.0));
    side(-30.0).refused(&["at [-30.00, 0.00, 0.00]", "towards -x"]);

    let mirrored = |z: f64| {
        let mut part = Part::plate();
        let hole = part.hole(4.0, 5.0, false);
        let placed = part.at(hole, 0.0, 0.0, z);
        let over = part.add(json!({"op": "mirror", "child": placed, "normal": {"x": 0, "y": 0, "z": 1}}));
        part.cut(&[over])
    };
    mirrored(6.0).holds(PLATE - bore(4.0, 5.0));
    mirrored(-6.0).refused(&["at [0.00, 0.00, 6.00]", "towards +z"]);

    let scaled = |z: f64| {
        let mut part = Part::plate();
        let hole = part.hole(2.0, 4.0, false);
        let larger = part.add(json!({"op": "scale", "child": hole, "by": {"x": 2, "y": 2, "z": 2}}));
        let placed = part.at(larger, 0.0, 0.0, z);
        part.cut(&[placed])
    };
    scaled(6.0).holds(PLATE - bore(4.0, 8.0));
    scaled(-6.0).refused(&["only the 1 mm"]);
}

/// The whole cut moved afterwards: the cutter is looked for where the material went.
#[test]
fn a_part_moved_after_its_cut_is_judged_where_it_was_built() {
    for (z, fine) in [(6.0, true), (-6.0, false)] {
        let mut part = Part::plate();
        let hole = part.hole(4.0, 5.0, false);
        let placed = part.at(hole, 5.0, 0.0, z);
        let mut part = part.cut(&[placed]);
        part.root = part.at(part.root, 100.0, 0.0, 40.0);
        if fine {
            part.holds(PLATE - bore(4.0, 5.0));
        } else {
            part.refused(&["holeFor(\"Ø4\", 5) at [105.00, 0.00, 34.00]"]);
        }
    }
}

#[test]
fn a_shallow_hole_that_was_asked_for_is_cut() {
    let mut part = Part::plate();
    let hole = part.hole(6.6, 0.3, false);
    let placed = part.at(hole, 0.0, 0.0, 6.0);
    part.cut(&[placed]).holds(PLATE - bore(6.6, 0.3));

    let mut part = Part::plate();
    let sink = part.countersink(1.0);
    let placed = part.at(sink, 0.0, 0.0, 6.0);
    part.cut(&[placed]).holds(PLATE - std::f64::consts::PI * 0.5_f64.powi(3) / 3.0);
}

/// Sheet no thicker than the overshoot: what it took is a hole right through.
#[test]
fn an_overshoot_that_goes_right_through_is_a_hole() {
    for thick in [0.3, 0.5] {
        let mut part = Part::block(60.0, 50.0, thick);
        let hole = part.hole(6.6, 12.0, true);
        let placed = part.at(hole, 0.0, 0.0, -thick / 2.0);
        part.cut(&[placed]).holds(3000.0 * thick - bore(6.6, thick));
    }
}

/// One set of screws cut from the lid and from the base: the base's tapped hole starts at the
/// joint and laps 0.5 mm into the lid, inside the lid's own clearance hole.
#[test]
fn an_overshoot_inside_the_hole_another_cutter_makes_is_left_alone() {
    let mut lid = Part::plate();
    let clearance = lid.hole(4.5, 12.0, true);
    let clearance = lid.at(clearance, 0.0, 0.0, 6.0);
    let tapped = lid.hole(3.3, 10.0, false);
    let tapped = lid.at(tapped, 0.0, 0.0, -6.0);
    lid.cut(&[clearance, tapped]).holds(PLATE - bore(4.5, 12.0));
}

/// The same lid with the clearance hole in a later cut, straight after, after a move, and after a turn.
#[test]
fn an_overshoot_a_later_cut_takes_with_its_own_hole_is_left_alone() {
    for between in ["nothing", "a move", "a turn"] {
        let mut lid = Part::plate();
        let tapped = lid.hole(3.3, 10.0, false);
        let tapped = lid.at(tapped, 0.0, 0.0, -6.0);
        let mut lid = lid.cut(&[tapped]);
        let clearance = lid.hole(4.5, 12.0, true);
        let clearance = match between {
            "a move" => {
                lid.root = lid.at(lid.root, 100.0, 0.0, 6.0);
                lid.at(clearance, 100.0, 0.0, 12.0)
            }
            "a turn" => {
                lid.root = lid.turned(lid.root, [1.0, 0.0, 0.0], 180.0);
                lid.at(clearance, 0.0, 0.0, 6.0)
            }
            _ => lid.at(clearance, 0.0, 0.0, 6.0),
        };
        lid.cut(&[clearance]).holds(PLATE - bore(4.5, 12.0));
    }

    let mut elsewhere = Part::plate();
    let tapped = elsewhere.hole(3.3, 10.0, false);
    let tapped = elsewhere.at(tapped, 0.0, 0.0, -6.0);
    let mut elsewhere = elsewhere.cut(&[tapped]);
    let clearance = elsewhere.hole(4.5, 12.0, true);
    let clearance = elsewhere.at(clearance, 15.0, 0.0, 6.0);
    elsewhere.cut(&[clearance]).refused(&["at [0.00, 0.00, -6.00]"]);
}

/// Two scraped plates, each cut from the other: looking for what comes later ends.
#[test]
fn two_scraped_parts_cut_from_each_other_do_not_go_round_for_ever() {
    let mut part = Part::plate();
    let hole = part.hole(3.3, 10.0, false);
    let hole = part.at(hole, 0.0, 0.0, -6.0);
    let one = part.add(json!({"op": "difference", "base": 0, "tools": [hole], "blend": 0}));
    let block = part.add(json!({"op": "cuboid", "size": {"x": 20, "y": 20, "z": 12}}));
    let other = part.add(json!({"op": "difference", "base": block, "tools": [hole], "blend": 0}));
    let a = part.add(json!({"op": "difference", "base": one, "tools": [other], "blend": 0}));
    let b = part.add(json!({"op": "difference", "base": other, "tools": [one], "blend": 0}));
    part.root = part.add(json!({"op": "union", "children": [a, b], "blend": 0}));
    assert!(part.built().is_err());
}

/// Stretched three times as wide, it reaches the two ribs under the plate.
#[test]
fn a_cutter_stretched_unevenly_is_left_alone() {
    let mut part = Part::plate();
    let rib = part.add(json!({"op": "cuboid", "size": {"x": 3, "y": 50, "z": 10}}));
    let ribs = [part.at(rib, 8.0, 0.0, -10.0), part.at(rib, -8.0, 0.0, -10.0)];
    part.root = part.add(json!({"op": "union", "children": [0, ribs[0], ribs[1]], "blend": 0}));
    let hole = part.hole(6.6, 8.0, false);
    let wide = part.add(json!({"op": "scale", "child": hole, "by": {"x": 3, "y": 1, "z": 1}}));
    let placed = part.at(wide, 0.0, 0.0, -6.0);
    let took = 38700.0 - part.cut(&[placed]).built().unwrap();
    assert!(took > 3.0 * bore(6.6, 0.5) + 100.0, "{took}");
}

/// A pattern's cutter hanging over the edge, and a cutter into a sloped or a round face: how much
/// of it was meant to meet the part is not known.
#[test]
fn a_cutter_over_an_edge_or_into_a_slope_is_left_alone() {
    let mut part = Part::plate();
    let hole = part.hole(6.6, 12.0, true);
    let over_the_edge = part.at(hole, 30.0, 0.0, -6.0);
    let took = PLATE - part.cut(&[over_the_edge]).built().unwrap();
    assert!((took - bore(6.6, 0.5) / 2.0).abs() < 1e-3, "{took}");

    let mut part = Part::plate();
    let hole = part.hole(6.6, 5.0, false);
    let leaning = part.turned(hole, [0.0, 1.0, 0.0], 40.0);
    let placed = part.at(leaning, 0.0, 0.0, 6.0);
    assert!(part.cut(&[placed]).built().is_ok());

    let mut rod = Part { nodes: vec![json!({"op": "cylinder", "r": 10, "h": 40})], root: 0 };
    let hole = rod.hole(6.6, 20.0, true);
    let sideways = rod.turned(hole, [0.0, 1.0, 0.0], 90.0);
    let placed = rod.at(sideways, 10.0, 0.0, 0.0);
    assert!(rod.cut(&[placed]).built().is_ok());
}

#[test]
fn a_modelled_thread_is_held_to_it_too() {
    let threaded = |z: f64| {
        let mut part = Part::plate();
        let thread = part.add(json!({"op": "thread", "diameter": 6, "pitch": 1, "from": -8, "to": 0.5,
            "hole_cutter": {"call": "threadedHole(\"M6\", 8)", "overshoot": 0.5}}));
        let placed = part.at(thread, 0.0, 0.0, z);
        part.cut(&[placed])
    };
    assert!(threaded(6.0).built().is_ok());
    threaded(-6.0).refused(&["threadedHole(\"M6\", 8) at [0.00, 0.00, -6.00]"]);
}

/// A plain cylinder in the same place is a 0.5 mm pocket somebody drew, and the cache that holds
/// the one does not answer for the other.
#[test]
fn the_same_solid_without_the_mark_is_cut_as_drawn() {
    let scrape = |marked: bool| {
        let mut part = Part::plate();
        let hole = part.hole(6.6, 12.0, true);
        let placed = part.at(hole, 0.0, 0.0, -6.0);
        if !marked {
            part.nodes[hole - 1].as_object_mut().unwrap().remove("hole_cutter");
        }
        part.cut(&[placed])
    };
    let mut cache = BuildCache::default();
    for marked in [false, true, false] {
        let part = scrape(marked);
        let doc = graph(json!({"units": "mm", "root": part.root, "nodes": part.nodes}));
        let built = with_reuse(&mut cache, &doc, || build(&doc));
        assert_eq!(built.is_err(), marked);
    }
}

/// An edit that takes the later cut away is refused, though the cut before it was built just now.
#[test]
fn a_cut_excused_by_a_later_one_is_not_remembered_without_it() {
    for turned in [false, true] {
        let mut lid = Part::plate();
        let tapped = lid.hole(3.3, 10.0, false);
        let tapped = lid.at(tapped, 0.0, 0.0, -6.0);
        let lid = lid.cut(&[tapped]);
        let scraped = lid.root;
        let mut lid = lid;
        let clearance = lid.hole(4.5, 12.0, true);
        let clearance = lid.at(clearance, 0.0, 0.0, 6.0);
        if turned {
            lid.root = lid.turned(lid.root, [1.0, 0.0, 0.0], 180.0);
        }
        let whole = lid.cut(&[clearance]);
        let mut cache = BuildCache::default();
        for (root, fine) in [(whole.root, true), (scraped, false), (whole.root, true)] {
            let nodes = &whole.nodes[..=root];
            let doc = graph(json!({"units": "mm", "root": root, "nodes": nodes}));
            let built = with_reuse(&mut cache, &doc, || build(&doc));
            assert_eq!(built.is_ok(), fine, "turned {turned}, root {root}");
        }
    }
}
