//! Pieces laid out from a build: its mesh and its exact faces, made here by hand.

use super::*;
use serde_json::{json, Value};

type Point = [f64; 3];

/// A body of flat faces, each its corners anticlockwise from outside.
#[derive(Clone)]
struct Solid {
    name: &'static str,
    faces: Vec<Vec<Point>>,
    /// Whether all but its two ends are facets of one round face.
    round: bool,
    up: Option<Point>,
    /// Give the planes' directions inwards, as the kernel does for a revolved solid.
    inwards: bool,
    /// Its faces are spline surfaces that happen to be flat, as a loft's sides are.
    spline: bool,
}

/// A key 50 long, 24 wide and 15 tall at its thick end, resting on its largest
/// face. Seen from the side, anticlockwise.
const KEY: [[f64; 2]; 5] = [[0.0, 0.0], [50.0, 0.0], [50.0, 6.0], [10.0, 15.0], [0.0, 15.0]];
const KEY_RESTS_ON_MM2: f64 = 50.0 * 24.0;

fn key(name: &'static str) -> Solid {
    prism(name, &KEY, 24.0)
}

fn prism(name: &'static str, side: &[[f64; 2]], width: f64) -> Solid {
    let half = width / 2.0;
    let right: Vec<Point> = side.iter().map(|[y, z]| [half, *y, *z]).collect();
    let left: Vec<Point> = side.iter().rev().map(|[y, z]| [-half, *y, *z]).collect();
    let mut faces = vec![right, left];
    for (i, [y, z]) in side.iter().enumerate() {
        let [next_y, next_z] = side[(i + 1) % side.len()];
        faces.push(vec![[-half, *y, *z], [-half, next_y, next_z], [half, next_y, next_z], [half, *y, *z]]);
    }
    Solid { name, faces, round: false, up: None, inwards: false, spline: false }
}

/// A coin standing on its rim, its faces square to y.
fn coin(name: &'static str, radius: f64, thick: f64) -> Solid {
    let around: Vec<[f64; 2]> = (0..48).map(|i| (f64::from(i) * 7.5 + 3.75).to_radians().sin_cos()).map(|(sin, cos)| [radius * cos, radius * sin]).collect();
    Solid { round: true, ..prism(name, &around, thick) }.mapped(|[x, y, z]| [-y, x, z])
}

fn about_x(degrees: f64) -> Matrix {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, cos, -sin], [0.0, sin, cos]]
}

impl Solid {
    fn mapped(mut self, to: impl Fn(Point) -> Point) -> Self {
        self.faces.iter_mut().flatten().for_each(|p| *p = to(*p));
        self
    }

    fn turned(self, by: &Matrix) -> Self {
        self.mapped(|p| times(by, p))
    }

    fn at(self, [x, y, z]: Point) -> Self {
        self.mapped(|p| [p[0] + x, p[1] + y, p[2] + z])
    }

    fn mirrored(self) -> Self {
        let mut twin = self.mapped(|[x, y, z]| [-x, y, z]);
        twin.faces.iter_mut().for_each(|face| face.reverse());
        twin
    }

    fn printed_up(mut self, up: Point) -> Self {
        let length = drawn::dot(up, up).sqrt();
        self.up = Some(up.map(|c| c / length));
        self
    }
}

/// Twice a face's area, along the way it faces out.
fn facing(face: &[Point]) -> Point {
    let mut sum = [0.0; 3];
    for i in 1..face.len() - 1 {
        let [a, b]: [Point; 2] = [i, i + 1].map(|j| std::array::from_fn(|k| face[j][k] - face[0][k]));
        for k in 0..3 {
            sum[k] += a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3];
        }
    }
    sum
}

/// The reply a worker would give for `solids`, and the graph that names them.
fn built(solids: &[Solid], brief: Option<Value>) -> (Doc, parcad_occt::Success) {
    let mut positions: Vec<f64> = Vec::new();
    let mut normals: Vec<f64> = Vec::new();
    let mut indices: Vec<usize> = Vec::new();
    let mut runs: Vec<Value> = Vec::new();
    let mut faces: Vec<Value> = Vec::new();
    let mut spans: Vec<Value> = Vec::new();
    for solid in solids {
        let first = indices.len() / 3;
        for (i, face) in solid.faces.iter().enumerate() {
            let kind = if solid.round && i > 1 { "cylinder" } else if solid.spline { "nurbs" } else { "plane" };
            let along = facing(face);
            let twice = drawn::dot(along, along).sqrt();
            let out = along.map(|c| c / twice);
            let corner = positions.len() / 3;
            runs.push(json!({ "face": faces.len(), "start": indices.len() / 3, "count": face.len() - 2 }));
            faces.push(json!({
                "area_mm2": twice / 2.0,
                "centroid": face[0],
                "adjacent": [],
                "surface": { "kind": kind, "direction": (kind != "nurbs").then(|| out.map(|c| if solid.inwards { -c } else { c })) },
                "body": solid.name,
            }));
            for point in face {
                positions.extend(point);
                normals.extend(out);
            }
            indices.extend((1..face.len() - 1).flat_map(|i| [corner, corner + i, corner + i + 1]));
        }
        spans.push(json!({
            "name": solid.name,
            "faces": solid.faces.len(),
            "edges": 0,
            "triangle_start": first,
            "triangle_count": indices.len() / 3 - first,
        }));
    }
    let bodies: Vec<Value> = solids
        .iter()
        .map(|solid| {
            let mut body = json!({ "name": solid.name, "child": 0 });
            if let Some([x, y, z]) = solid.up {
                body["printed_up"] = json!({ "x": x, "y": y, "z": z });
            }
            body
        })
        .collect();
    let mut doc = json!({ "units": "mm", "root": 1, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
        { "op": "bodies", "bodies": bodies },
    ] });
    if let Some(brief) = brief {
        doc["brief"] = brief;
    }
    let doc = parcad_core::envelope::parse_doc(doc).unwrap();
    let reply = json!({
        "positions": positions,
        "normals": normals,
        "indices": indices,
        "face_runs": runs,
        "faces": faces,
        "bodies": spans,
        "deflection_mm": 0.01,
        "edges": [],
        "topology": { "faces": 1, "edges": 1 },
        "timings": serde_json::to_value(parcad_occt::protocol::Timings::default()).unwrap(),
        "step_path": null,
        "stl_path": null,
    });
    (doc, serde_json::from_value(reply).unwrap())
}

fn pieces_of(doc: &Doc, s: &parcad_occt::Success) -> Vec<Piece> {
    let (whole, _) = crate::measured::measure_brep(doc, s).unwrap();
    let (reports, fits) = crate::body_reports(s);
    pieces(doc, s, &whole, &reports, &fits)
}

fn laid_for(solids: &[Solid], brief: Option<Value>) -> PrintLayout {
    let (doc, s) = built(solids, brief);
    lay(pieces_of(&doc, &s), doc.brief.as_ref().and_then(|brief| brief.bed())).unwrap()
}

fn laid(solids: &[Solid]) -> PrintLayout {
    laid_for(solids, None)
}

fn stood(piece: &LaidPiece, p: Point) -> Point {
    std::array::from_fn(|r| piece.pose[r * 4] * p[0] + piece.pose[r * 4 + 1] * p[1] + piece.pose[r * 4 + 2] * p[2] + piece.pose[r * 4 + 3])
}

/// The box round a piece where it stands.
fn stands(piece: &LaidPiece, solid: &Solid) -> [Point; 2] {
    let at: Vec<Point> = solid.faces.iter().flatten().map(|p| stood(piece, *p)).collect();
    let least = |k: usize| at.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    let most = |k: usize| at.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
    [std::array::from_fn(least), std::array::from_fn(most)]
}

/// Where the key's thick end is from its thin one, as it stands.
fn thick_end(piece: &LaidPiece, solid: &Solid) -> [i32; 2] {
    let ends = [&solid.faces[6], &solid.faces[3]].map(|face| stood(piece, face[0]));
    [0, 1].map(|k| ((ends[0][k] - ends[1][k]) / 50.0).round() as i32)
}

#[test]
fn the_pieces_stand_about_the_middle_of_the_bed_and_apart() {
    let down = [0.0, 0.0, -1.0];
    let solids = [
        prism("hood", &[[0.0, 0.0], [70.0, 0.0], [70.0, 40.0], [0.0, 40.0]], 72.0).printed_up(down),
        coin("dial", 36.0, 28.0).printed_up([0.0, -1.0, 0.0]),
        key("left").at([-26.0, 0.0, 0.0]),
        key("right").at([26.0, 0.0, 0.0]),
        prism("pad", &[[0.0, 0.0], [110.0, 0.0], [110.0, 2.0], [0.0, 2.0]], 72.0).at([0.0, 0.0, -30.0]),
    ];
    let laid = laid(&solids);
    assert_eq!(laid.beds, [[0.0; 3]]);
    let boxes: Vec<[Point; 2]> = laid.pieces.iter().zip(&solids).map(|(piece, solid)| stands(piece, solid)).collect();
    for k in 0..2 {
        let low = boxes.iter().map(|b| b[0][k]).fold(f64::INFINITY, f64::min);
        let high = boxes.iter().map(|b| b[1][k]).fold(f64::NEG_INFINITY, f64::max);
        assert!((low + high).abs() < 1e-3, "the group is off the middle along {k}: {low} to {high}");
        assert!(high <= 256.0 / 2.0 - GAP_MM, "off the bed: {high}");
    }
    for (i, a) in boxes.iter().enumerate() {
        assert!(a[0][2].abs() < 1e-6, "{} stands on the bed", laid.pieces[i].name);
        let clear = |b: &[Point; 2]| (0..2).any(|k| a[0][k] >= b[1][k] + GAP_MM - 1e-6 || b[0][k] >= a[1][k] + GAP_MM - 1e-6);
        assert!(boxes[..i].iter().all(clear), "{} is in another's place", laid.pieces[i].name);
    }
    assert!(laid.pieces.iter().all(|piece| piece.on_edge.is_none()), "every one lies flat");
}

#[test]
fn alike_pieces_lie_alike_and_square_to_the_bed() {
    // Drawn at three angles, one of them a mirror image, and each with its own way up.
    let tilt = about_x(12.0);
    let up = |tilt: &Matrix| [0, 1, 2].map(|k| tilt[k][2]);
    let turned = after(&about_z(37.0), &tilt);
    let round = after(&about_z(180.0), &tilt);
    let solids = [
        key("key0").turned(&tilt).printed_up(up(&tilt)),
        key("key1").turned(&turned).at([60.0, 0.0, 0.0]).printed_up(up(&turned)),
        key("key2").mirrored().turned(&round).at([120.0, 0.0, 9.0]).printed_up(up(&round)),
    ];
    let laid = laid(&solids);
    let boxes: Vec<[Point; 2]> = laid.pieces.iter().zip(&solids).map(|(piece, solid)| stands(piece, solid)).collect();
    for (piece, solid) in laid.pieces.iter().zip(&solids) {
        assert_eq!(piece.size, [24.0, 50.0, 15.0], "{} is as wide as it is, so it lies square", piece.name);
        assert_eq!(thick_end(piece, solid), thick_end(&laid.pieces[0], &solids[0]), "{} points another way", piece.name);
    }
    for pair in boxes.windows(2) {
        assert!((pair[1][0][0] - pair[0][1][0] - GAP_MM).abs() < 1e-3 && (pair[1][0][1] - pair[0][0][1]).abs() < 1e-3, "one row, in the script's order: {boxes:?}");
    }
}

#[test]
fn a_piece_drawn_on_its_edge_is_laid_on_its_largest_side_and_said_to_have_no_way_up() {
    let tilted = |name| key(name).turned(&about_x(12.0));
    let plate = prism("plate", &[[0.0, 0.0], [40.0, 0.0], [40.0, 3.0], [0.0, 3.0]], 40.0).at([0.0, 0.0, -20.0]);
    let untold = laid(&[tilted("key"), plate.clone()]);
    let [piece, flat] = untold.pieces.as_slice() else { panic!("two pieces") };
    assert_eq!((flat.on_edge.as_ref(), serde_json::to_value(piece).unwrap()["on_edge"].as_str()), (None, Some("laid_flat")));
    assert!(serde_json::to_value(flat).unwrap().get("on_edge").is_none());
    let best = piece.on_edge.as_ref().unwrap().ways[0];
    assert_eq!((best.call().as_str(), best.area_mm2.round(), round_mm(best.tall_mm)), (".printedUp([0, -0.20791, 0.97815])", KEY_RESTS_ON_MM2, 15.0));
    let told = untold.told().unwrap();
    assert!(told.contains("`key` would stand on an edge as drawn and has no .printedUp()") && !told.contains("turned the way up it prints"), "{told}");
    // The numbers it is offered in are the ones a script gives back, and nothing moves when it does.
    let settled = laid(&[tilted("key").printed_up([0.0, -0.20791, 0.97815]), plate]);
    assert_eq!((settled.pieces[0].on_edge.as_ref(), settled.pieces[0].size, piece.size), (None, [24.0, 50.0, 15.0], [24.0, 50.0, 15.0]));
    assert!(settled.pieces[0].pose.iter().zip(piece.pose).all(|(a, b)| (a - b).abs() < 1e-3), "{:?} against {:?}", settled.pieces[0].pose, piece.pose);
    assert!(settled.told().unwrap().contains("`key` turned the way up it prints"));
}

#[test]
fn a_side_the_bed_does_not_take_is_passed_over_for_one_it_does() {
    // 200 long on its large side and 40 tall on its end, on a bed 180 across.
    let slab = prism("slab", &[[0.0, 0.0], [200.0, 0.0], [200.0, 40.0], [0.0, 40.0]], 60.0).turned(&about_x(12.0));
    let mini = json!({ "printer": { "name": "low", "bed": [120, 120, 220] } });
    let on_low = laid_for(&[slab.clone()], Some(mini));
    assert_eq!((on_low.pieces[0].size[2], on_low.pieces[0].over_by.as_ref()), (200.0, None), "stood on its end");
    assert!(on_low.pieces[0].on_edge.as_ref().unwrap().ways.iter().all(|way| way.tall_mm > 199.0), "a side it does not go on is not offered");
    assert_eq!(laid(&[slab]).pieces[0].size[2], 40.0);
    // A disc the bed takes only on its rim is left there, and flagged as standing on it.
    let narrow = json!({ "printer": { "name": "narrow", "bed": [160, 100, 220] } });
    let disc = laid_for(&[coin("disc", 75.0, 2.0)], Some(narrow));
    assert!(disc.pieces[0].size[2] > 149.0 && disc.pieces[0].over_by.is_none(), "{:?}", disc.pieces[0].size);
    assert_eq!(serde_json::to_value(&disc.pieces[0]).unwrap()["on_edge"].as_str(), Some("on_edge"));
}

#[test]
fn a_thin_ring_drawn_upright_lies_flat_whichever_way_the_kernel_says_its_side_faces() {
    for inwards in [false, true] {
        let laid = laid(&[Solid { inwards, ..coin("trim", 25.0, 2.0) }]);
        assert_eq!(laid.pieces[0].size[2], 2.0, "it lies flat, never on its rim");
        let edge = laid.pieces[0].on_edge.as_ref().expect("nobody gave it a way up");
        let ways: Vec<String> = edge.ways.iter().take(2).map(Way::call).collect();
        assert_eq!(ways, [".printedUp(\"-y\")", ".printedUp(\"+y\")"], "inwards: {inwards}");
        assert_eq!(round_mm(edge.ways[0].tall_mm), 2.0);
    }
}

#[test]
fn a_way_up_that_leaves_an_edge_down_is_said_unless_it_prints_on_supports() {
    let given = [key("key").turned(&about_x(12.0)).printed_up([0.0, 0.0, 1.0]), key("other").at([40.0, 0.0, 0.0])];
    let as_given = laid(&given);
    let edge = as_given.pieces[0].on_edge.clone().unwrap();
    assert_eq!((edge.given, edge.laid, serde_json::to_value(&edge).unwrap().as_str()), (Some([0.0, 0.0, 1.0]), None, Some("on_edge")));
    assert_eq!(as_given.pieces[0].pose[8..11], [0.0, 0.0, 1.0], "its author's word stands");
    assert_eq!(laid_for(&given, Some(json!({ "supports": true }))).pieces[0].on_edge, None);
}

/// 200 square and 5 thick, turned on the bed so its box is 283 across.
fn plate_across_the_bed(name: &'static str) -> Solid {
    prism(name, &[[0.0, 0.0], [200.0, 0.0], [200.0, 5.0], [0.0, 5.0]], 200.0).turned(&about_z(45.0))
}

#[test]
fn a_piece_the_bed_takes_only_square_to_it_is_turned_and_never_told_to_be_cut() {
    let up = [0.0, 0.0, 1.0];
    for plate in [plate_across_the_bed("plate"), plate_across_the_bed("plate").printed_up(up), plate_across_the_bed("plate").printed_up([0.0, 0.0, -1.0])] {
        let (doc, s) = built(&[plate], None);
        let pieces = pieces_of(&doc, &s);
        let fits = fit(&pieces, &usual_bed());
        let piece = &lay(pieces, None).unwrap().pieces[0];
        assert_eq!((piece.size, piece.over_by.as_ref(), fits.fits), ([200.0, 200.0, 5.0], None, true));
        assert_ne!(fits.lying, Some("as drawn"));
    }
    // On its edge as drawn, the large side is the one it is laid on, for all that its box is wider there.
    let on_edge = laid(&[plate_across_the_bed("plate").turned(&about_x(12.0))]);
    assert_eq!((on_edge.pieces[0].size, on_edge.pieces[0].over_by.as_ref()), ([200.0, 200.0, 5.0], None));
    // Too big either way: the bed's verdict and the view name one size.
    let long = prism("rail", &[[0.0, 0.0], [300.0, 0.0], [300.0, 5.0], [0.0, 5.0]], 40.0).turned(&about_z(30.0));
    let (doc, s) = built(&[long], None);
    let pieces = pieces_of(&doc, &s);
    assert_eq!(fit(&pieces, &usual_bed()).over_by.as_deref(), Some("300.0 mm long against 256"));
    assert_eq!(lay(pieces, None).unwrap().pieces[0].over_by.as_deref(), Some("300.0 mm long against 256"));
}

#[test]
fn a_loft_lying_on_a_straight_side_lies_flat() {
    let laid = laid(&[Solid { spline: true, ..key("bar") }, Solid { spline: true, ..key("tilted").turned(&about_x(12.0)).at([60.0, 0.0, 0.0]) }]);
    assert_eq!((laid.pieces[0].on_edge.as_ref(), laid.pieces[0].size), (None, [24.0, 50.0, 15.0]));
    let edge = laid.pieces[1].on_edge.as_ref().unwrap();
    assert_eq!((edge.ways[0].area_mm2.round(), laid.pieces[1].size), (KEY_RESTS_ON_MM2, [24.0, 50.0, 15.0]));
}

#[test]
fn bodies_printed_in_place_stand_as_drawn_and_are_asked_for_no_way_up() {
    // Two leaves on their knuckles, one reaching into the other's box.
    let leaf = |name| key(name).turned(&about_x(12.0));
    let (doc, mut s) = built(&[leaf("a"), leaf("b").at([23.5, 0.0, 0.0]), leaf("lid").at([90.0, 0.0, 40.0])], None);
    let clear = |a: &str, b: &str| json!({ "a": a, "b": b, "verdict": "clear", "interference_mm3": 0.0, "clearance_mm": 0.3 });
    s.between = serde_json::from_value(json!([clear("a", "b")])).unwrap();
    let laid = lay(pieces_of(&doc, &s), None).unwrap();
    assert_eq!(laid.pieces.iter().map(|piece| (piece.name.as_str(), piece.on_edge.is_some())).collect::<Vec<_>>(), [("a + b", false), ("lid", true)]);
    assert_eq!(laid.pieces[0].pose[8..11], [0.0, 0.0, 1.0], "no other way up");
}
