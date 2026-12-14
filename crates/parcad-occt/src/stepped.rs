//! Counterbore bridging: steps cut over a hole that opens up out of a flat
//! ceiling, so every layer above it is laid wall to wall. One layer up, a slot
//! the hole's width run the way the ceiling's own strands lie; a second, the
//! hole squared off across that slot; above, the hole as drawn. What is cut is
//! found on the solid, never asked of the script: docs/GOTCHAS.md, "A stepped
//! bridge is cut where the ceiling says".

use crate::overhang::held_edges;
use crate::perceive::describe_faces;
use glam::{DMat3, DQuat, DVec3};
use opencascade::primitives::{BooleanShape, Edge, Face, PointState, Shape, SolidProbe, Wire};
use parcad_core::planar_supports;
use std::collections::HashSet;

type P2 = [f64; 2];

/// How squarely a ceiling must face down: the steps are cut square to `up`.
const FLAT: f64 = 1e-9;
/// How near the lowest point a face may sit and be the bed, not a ceiling.
const BED_TOLERANCE_MM: f64 = 0.01;
/// How far an outline's sampled points may stray from its edge.
const OUTLINE_DEFLECTION_MM: f64 = 0.01;
/// How many strands a ceiling is crossed by to rank a direction.
const STRANDS: usize = 2048;
/// How far inside a hole's edge, and outside it, its wall is probed.
const NUDGE_MM: f64 = 0.01;
/// How near two edge ends are the same vertex.
const JOIN_MM: f64 = 1e-6;
/// How far past the ceiling a slot's box runs where nothing lies beyond.
const BEYOND_MM: f64 = 1.0;

/// What to cut, and what was looked at to decide it.
#[derive(Default)]
pub(crate) struct Steps {
    /// One per ceiling: its slots and squares, clipped to over the ceiling,
    /// with the tags of the holes' walls.
    pub tools: Vec<(Shape, Vec<String>)>,
    /// What those take from a solid whose holes run straight up.
    pub takes_mm3: f64,
    /// Holes stepped over.
    pub stepped: usize,
    /// Holes left as drawn, each where it is: not open straight up for two layers.
    pub left: Vec<DVec3>,
    /// With `on`: each tag of it that names a hole in a ceiling, by its wall
    /// or the ceiling round it, stepped or not.
    pub named: Vec<String>,
    /// With `on`: the named holes left as drawn, by the tags naming each and where it is.
    pub named_left: Vec<(Vec<String>, DVec3)>,
    /// With `on`: a named hole, by its tags and where it is, whose slot runs
    /// through the hole at the second place, which `on` does not name, and
    /// that hole's wall tags.
    pub crossed: Vec<(Vec<String>, DVec3, DVec3, Vec<String>)>,
}

struct Hole {
    face: Face,
    area: f64,
    centre: DVec3,
    outline: Vec<P2>,
    /// The tags of its wall.
    tags: Vec<String>,
    /// The tags of `on` that name it, by its wall or its ceiling.
    naming: Vec<String>,
    /// Along and across the strands, exact: `[low, high]` each.
    along: [f64; 2],
    across: [f64; 2],
}

/// The steps over every hole in a ceiling of `shape` as it prints, `up` a unit
/// vector and `layer` the height of each: only the holes whose wall, or the
/// ceiling round them, carries one of `on`, every hole when `on` is empty.
/// `tags` are each face's, in `shape`'s own order.
pub(crate) fn steps(shape: &Shape, up: DVec3, layer: f64, tags: &[Vec<String>], on: &[String]) -> Steps {
    let seed = if up.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let e1 = up.cross(seed).normalize();
    let e2 = up.cross(e1);
    let flat = |p: DVec3| [p.dot(e1), p.dot(e2)];
    let Some(bed) = in_frame(shape, e1, e2, up).bounds_optimal().map(|(low, _)| low.z) else {
        return Steps::default();
    };
    let described = describe_faces(shape);
    let mut probe = shape.solid_probe();
    let mut found = Steps::default();
    let no_tags: Vec<String> = Vec::new();
    let tags_of = |at: usize| tags.get(at).unwrap_or(&no_tags);
    // Which faces share each edge, so a hole's ring finds its wall; only `on` needs it.
    let edges_of_faces: Vec<(Edge, usize)> =
        if on.is_empty() { Vec::new() } else { shape.faces().enumerate().flat_map(|(at, face)| face.edges().map(move |edge| (edge, at))).collect() };
    let mut faces_of_edge: std::collections::HashMap<_, Vec<usize>> = std::collections::HashMap::new();
    for (edge, at) in &edges_of_faces {
        faces_of_edge.entry(edge.identity()).or_default().push(*at);
    }

    for (at_face, (face, summary)) in shape.faces().zip(&described).enumerate() {
        let faces_down = summary.surface.kind == "plane" && summary.surface.direction.is_some_and(|d| (DVec3::from(d) + up).length() <= FLAT);
        let height = DVec3::from(summary.centroid).dot(up);
        if !faces_down || height - bed <= BED_TOLERANCE_MM {
            continue;
        }
        let outer: Vec<Edge> = face.outer_wire().edges().collect();
        let outer_ids: HashSet<_> = outer.iter().map(Edge::identity).collect();
        let edges: Vec<Edge> = face.edges().collect();
        let inner: Vec<Edge> = edges.iter().filter(|e| !outer_ids.contains(&e.identity())).cloned().collect();
        if inner.is_empty() {
            continue;
        }

        let sampled = |edge: &Edge| -> Vec<P2> { edge.approximation_within(OUTLINE_DEFLECTION_MM).map(flat).collect() };
        let mut holes: Vec<Hole> = Vec::new();
        let mut bystanders: Vec<Hole> = Vec::new();
        for ring in rings(inner) {
            let outline: Vec<P2> = ring.iter().flat_map(&sampled).collect();
            let hole = Face::from_wire(&Wire::from_edges(ring.iter()));
            let (area, centre) = Shape::from(hole.clone()).surface_properties();
            let mut wall: Vec<String> = Vec::new();
            for edge in &ring {
                for &at in faces_of_edge.get(&edge.identity()).into_iter().flatten().filter(|&&at| at != at_face) {
                    for tag in tags_of(at) {
                        if !wall.contains(tag) {
                            wall.push(tag.clone());
                        }
                    }
                }
            }
            let naming: Vec<String> = on.iter().filter(|tag| wall.contains(tag) || tags_of(at_face).contains(tag)).cloned().collect();
            for tag in &naming {
                if !found.named.contains(tag) {
                    found.named.push(tag.clone());
                }
            }
            let chosen = on.is_empty() || !naming.is_empty();
            let open = runs_straight_up(&mut probe, &face, &ring, up, layer);
            let hole = Hole { face: hole, area, centre, outline, tags: wall, naming, along: [0.0; 2], across: [0.0; 2] };
            match (chosen, open) {
                (true, true) => holes.push(hole),
                (true, false) => {
                    if !on.is_empty() {
                        found.named_left.push((hole.naming.clone(), centre));
                    }
                    found.left.push(centre);
                }
                (false, true) => bystanders.push(hole),
                (false, false) => {}
            }
        }
        if holes.is_empty() {
            continue;
        }

        // The ceiling as it would be with no hole in it: its outer edges, each a wall or not.
        let held = held_edges(&mut probe, &face, up);
        let walls: Vec<([P2; 2], bool)> = edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| outer_ids.contains(&edge.identity()))
            .flat_map(|(at, edge)| {
                let support = held.contains(&at);
                sampled(edge).windows(2).map(|w| ([w[0], w[1]], support)).collect::<Vec<_>>()
            })
            .collect();
        let outline: Vec<[P2; 2]> = walls.iter().map(|(segment, _)| *segment).collect();

        let way = strand_way(&walls, &edges.iter().map(&sampled).collect::<Vec<_>>(), &holes);
        let u = e1 * way[0] + e2 * way[1];
        let v = e1 * -way[1] + e2 * way[0];
        for hole in holes.iter_mut().chain(bystanders.iter_mut()) {
            let Some((low, high)) = in_frame(&Shape::from(hole.face.clone()), u, v, up).bounds_optimal() else { continue };
            hole.along = [low.x, high.x];
            hole.across = [low.y, high.y];
        }

        // Holes side by side along the strands share a slot: a strand cannot pass between them.
        holes.sort_by(|a, b| a.across[0].total_cmp(&b.across[0]));
        let mut boxes: Vec<Shape> = Vec::new();
        let mut at = 0;
        while at < holes.len() {
            let mut band = holes[at].across;
            let mut end = at + 1;
            while end < holes.len() && holes[end].across[0] <= band[1] + JOIN_MM {
                band[1] = band[1].max(holes[end].across[1]);
                end += 1;
            }
            let together = &holes[at..end];
            let slots = merged(together.iter().map(|hole| {
                let (from, to) = planar_supports::band_run(&outline, way, (band[0], band[1]), (hole.along[0], hole.along[1]), BEYOND_MM);
                [from, to]
            }));
            // A hole `on` leaves out that lies in the band is cut through by its slot.
            for other in &bystanders {
                let in_band = other.across[0] < band[1] - JOIN_MM && band[0] + JOIN_MM < other.across[1];
                if in_band && slots.iter().any(|run| other.along[0] < run[1] - JOIN_MM && run[0] + JOIN_MM < other.along[1]) {
                    let mut naming: Vec<String> = Vec::new();
                    for tag in together.iter().flat_map(|hole| &hole.naming) {
                        if !naming.contains(tag) {
                            naming.push(tag.clone());
                        }
                    }
                    found.crossed.push((naming, together[0].centre, other.centre, other.tags.clone()));
                }
            }
            let squares = merged(together.iter().map(|hole| hole.along));
            let place = |along: f64, across: f64, rise: f64| u * along + v * across + up * (height + rise);
            let slab = |[from, to]: [f64; 2], rise: f64| {
                let corners = [place(from, band[0], rise), place(to, band[0], rise), place(to, band[1], rise), place(from, band[1], rise)];
                let sides: Vec<Edge> = (0..4).map(|k| Edge::segment(corners[k], corners[(k + 1) % 4])).collect();
                outward(Shape::from(Face::from_wire(&Wire::from_edges(sides.iter())).extrude(up * layer)))
            };
            boxes.extend(slots.into_iter().map(|run| slab(run, 0.0)));
            boxes.extend(squares.into_iter().map(|run| slab(run, layer)));
            at = end;
        }

        let over = outward(Shape::from(Face::from_wire(&face.outer_wire()).extrude(up * 2.0 * layer)));
        let Some((first, rest)) = boxes.split_first() else { continue };
        let cut = if rest.is_empty() { first.clone() } else { BooleanShape::fuse_all(first, rest).shape };
        let tool = BooleanShape::common(&over, &cut).shape;
        found.takes_mm3 += tool.signed_volume().abs() - holes.iter().map(|hole| hole.area * 2.0 * layer).sum::<f64>();
        found.stepped += holes.len();
        let mut carried: Vec<String> = Vec::new();
        for tag in holes.iter().flat_map(|hole| &hole.tags) {
            if !carried.contains(tag) {
                carried.push(tag.clone());
            }
        }
        found.tools.push((tool, carried));
    }
    found
}

/// The edges of `ceiling`, by their place among its edges, round the holes
/// [`steps`] would step over at this `layer`.
pub(crate) fn stepped_edges(probe: &mut SolidProbe, ceiling: &Face, up: DVec3, layer: f64) -> Vec<usize> {
    let outer: Vec<Edge> = ceiling.outer_wire().edges().collect();
    let outer_ids: HashSet<_> = outer.iter().map(Edge::identity).collect();
    let edges: Vec<Edge> = ceiling.edges().collect();
    let inner: Vec<Edge> = edges.iter().filter(|e| !outer_ids.contains(&e.identity())).cloned().collect();
    let stepped: Vec<Edge> = rings(inner).into_iter().filter(|ring| runs_straight_up(probe, ceiling, ring, up, layer)).flatten().collect();
    let round: HashSet<_> = stepped.iter().map(Edge::identity).collect();
    edges.iter().enumerate().filter(|(_, edge)| round.contains(&edge.identity())).map(|(at, _)| at).collect()
}

/// `shape` turned so `u`, `v`, `w` — orthonormal, right-handed — lie along x, y, z.
pub(crate) fn in_frame(shape: &Shape, u: DVec3, v: DVec3, w: DVec3) -> Shape {
    let (axis, angle) = DQuat::from_mat3(&DMat3::from_cols(u, v, w).transpose()).to_axis_angle();
    if angle.abs() < 1e-12 {
        shape.clone()
    } else {
        shape.rotated(DVec3::ZERO, axis, angle)
    }
}

/// A solid facing outward, whichever way its profile faced when it was extruded.
pub(crate) fn outward(solid: Shape) -> Shape {
    if solid.signed_volume() < 0.0 {
        solid.reversed()
    } else {
        solid
    }
}

/// Edges gathered into the closed rings they draw, each in order round its ring.
fn rings(mut edges: Vec<Edge>) -> Vec<Vec<Edge>> {
    let near = |a: DVec3, b: DVec3| (a - b).length() <= JOIN_MM;
    let mut rings = Vec::new();
    while let Some(first) = edges.pop() {
        let start = first.start_point();
        let mut tip = first.end_point();
        let mut ring = vec![first];
        while !near(tip, start) {
            let Some(next) = edges.iter().position(|e| near(e.start_point(), tip) || near(e.end_point(), tip)) else { break };
            let edge = edges.swap_remove(next);
            tip = if near(edge.start_point(), tip) { edge.end_point() } else { edge.start_point() };
            ring.push(edge);
        }
        if near(tip, start) {
            rings.push(ring);
        }
    }
    rings
}

/// Whether the hole `ring` bounds in `ceiling` is open for two layers up with
/// its wall square to the ceiling: air just inside each edge, material just
/// outside it, at three heights. A boss hanging from the ceiling, a hole under
/// two layers deep and one that flares or narrows are none of them stepped.
fn runs_straight_up(probe: &mut SolidProbe, ceiling: &Face, ring: &[Edge], up: DVec3, layer: f64) -> bool {
    let level = |p: DVec3| p - up * p.dot(up);
    let mut air = Vec::new();
    let mut material = Vec::new();
    for edge in ring {
        let (at, derivative) = edge.middle();
        let along = if edge.is_reversed() { -derivative } else { derivative };
        // Out of the ceiling across its own edge, as `held_edges` has it: into the hole.
        let into = level(-ceiling.normal_at(at).cross(along));
        if into.length() <= 1e-9 {
            return false;
        }
        let into = into.normalize() * NUDGE_MM;
        for rise in [0.5 * layer, 1.5 * layer, 2.0 * layer - 1e-3] {
            air.push(at + into + up * rise);
            material.push(at - into + up * rise);
        }
    }
    probe.classify_points(&air, 1e-4).iter().all(|state| *state == PointState::Outside)
        && probe.classify_points(&material, 1e-4).iter().all(|state| *state == PointState::Inside)
}

/// The way a ceiling's strands lie: of the directions its straight edges run
/// and cross — the frame's own for a ceiling with none — the one that leaves
/// least of the ceiling hanging with its holes filled in, then the one whose
/// longest bridge, on either step, is shortest.
fn strand_way(walls: &[([P2; 2], bool)], edges: &[Vec<P2>], holes: &[Hole]) -> P2 {
    let wedge = |a: P2, b: P2| a[0] * b[1] - a[1] * b[0];
    let dot = |a: P2, b: P2| a[0] * b[0] + a[1] * b[1];
    let mut ways: Vec<P2> = Vec::new();
    for line in edges {
        let (Some(&a), Some(&b)) = (line.first(), line.last()) else { continue };
        let chord = [b[0] - a[0], b[1] - a[1]];
        let length = chord[0].hypot(chord[1]);
        if length < JOIN_MM {
            continue;
        }
        let d = [chord[0] / length, chord[1] / length];
        if line.iter().any(|p| wedge(d, [p[0] - a[0], p[1] - a[1]]).abs() > 1e-7) {
            continue;
        }
        for way in [d, [-d[1], d[0]]] {
            let way = if way[0] < -1e-12 || (way[0].abs() <= 1e-12 && way[1] < 0.0) { [-way[0], -way[1]] } else { way };
            if !ways.iter().any(|w| wedge(*w, way).abs() < 1e-9) {
                ways.push(way);
            }
        }
    }
    if ways.is_empty() {
        ways = vec![[1.0, 0.0], [0.0, 1.0]];
    }
    ways.sort_by(|a, b| a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0])));
    let extent = |points: &mut dyn Iterator<Item = P2>, measure: &dyn Fn(P2) -> f64| {
        let (low, high) = points.map(measure).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), c| (low.min(c), high.max(c)));
        (high - low).max(0.0)
    };
    let scored: Vec<(P2, f64, f64)> = ways
        .iter()
        .map(|&way| {
            let hanging = planar_supports::hanging(walls, way, STRANDS).area;
            let run = extent(&mut walls.iter().flat_map(|(segment, _)| *segment), &|p| dot(p, way));
            let width = holes.iter().map(|hole| extent(&mut hole.outline.iter().copied(), &|p| wedge(way, p))).fold(0.0, f64::max);
            (way, hanging, run.max(width))
        })
        .collect();
    let least = scored.iter().map(|(_, hanging, _)| *hanging).fold(f64::INFINITY, f64::min);
    scored
        .iter()
        .filter(|(_, hanging, _)| *hanging <= least + 1e-6 * least.max(1.0))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map_or([1.0, 0.0], |(way, _, _)| *way)
}

/// Stretches that overlap or touch, joined.
fn merged(runs: impl Iterator<Item = [f64; 2]>) -> Vec<[f64; 2]> {
    let mut runs: Vec<[f64; 2]> = runs.collect();
    runs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut joined: Vec<[f64; 2]> = Vec::new();
    for run in runs {
        match joined.last_mut() {
            Some(last) if run[0] <= last[1] + JOIN_MM => last[1] = last[1].max(run[1]),
            _ => joined.push(run),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use crate::backend::build_part;
    use crate::overhang::overhang;
    use parcad_core::brief::OVERHANG_FROM_BED_DEG;
    use crate::perceive::Body;
    use crate::protocol::Overhang;
    use glam::DVec3;
    use parcad_core::graph::Doc;
    use std::f64::consts::PI;

    /// What two volume integrals of a part this size may differ by. A slot a
    /// sample short of its wall left 3e-4 mm³ of ceiling, so no looser.
    const VOLUME_NOISE_MM3: f64 = 1e-6;

    /// A 20 x 20 x 10 block with a Ø8 counterbore 5 deep in the face it prints
    /// on and a Ø4 hole on through; `last` is the node the part ends on.
    fn counterbored(last: &str) -> String {
        format!(
            r#"{{"units":"mm","root":7,"nodes":[
            {{"op":"cuboid","size":{{"x":20,"y":20,"z":10}},"tag":"block"}},
            {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":5}}}},
            {{"op":"cylinder","r":4,"h":6,"tag":"counterbore"}},
            {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":2}}}},
            {{"op":"cylinder","r":2,"h":20,"tag":"hole"}},
            {{"op":"translate","child":4,"by":{{"x":0,"y":0,"z":5}}}},
            {{"op":"difference","base":1,"tools":[3,5],"blend":0}},
            {last}]}}"#
        )
    }

    fn built(json: &str) -> (f64, Overhang) {
        measured(json, DVec3::Z)
    }

    fn measured(json: &str, up: DVec3) -> (f64, Overhang) {
        let doc: Doc = serde_json::from_str(json).unwrap();
        let part = build_part(&doc).unwrap();
        part.shape.check_validity(true).unwrap();
        let body = Body::new(None, &part.shape, &part.names[0]);
        let mesh = body.shape.mesh();
        let mut faces = crate::perceive::describe_faces(body.shape);
        for (face, tags) in faces.iter_mut().zip(&body.face_tags) {
            face.tags = tags.clone();
        }
        (part.shape.signed_volume(), overhang(&body, &mesh, &faces, up, false, OVERHANG_FROM_BED_DEG))
    }

    fn refusal(json: &str) -> String {
        let doc: Doc = serde_json::from_str(json).unwrap();
        build_part(&doc).err().expect("refused").to_string()
    }

    /// The slot is the hole's width across the counterbore, a chord band of a
    /// circle of radius 4; the square is the hole's own. What they take is
    /// closed form, and so is what hung before: the band less the hole.
    #[test]
    fn a_hole_in_a_counterbore_is_stepped_to_a_slot_and_a_square() {
        let (plain, hung) = built(&counterbored(r#"{"op":"translate","child":6,"by":{"x":0,"y":0,"z":0}}"#));
        let (stepped, held) = built(&counterbored(r#"{"op":"bridge_holes","child":6,"layer":0.2}"#));
        let band = 2.0 * (2.0 * 12f64.sqrt() + 16.0 * 0.5f64.asin());
        let takes = 0.2 * (band - 4.0 * PI) + 0.2 * (16.0 - 4.0 * PI);
        assert!((plain - stepped - takes).abs() < VOLUME_NOISE_MM3, "took {} for {takes}", plain - stepped);
        assert!((hung.bridges[0].hanging_mm2 - (band - 4.0 * PI)).abs() < 0.1, "{:?}", hung.bridges);
        // Two halves of the ceiling, two ends of the slot, four corners of the square: every one a bridge.
        assert_eq!((held.face_count, held.bridges.len()), (8, 8), "{:?}", held.bridges);
        // What hangs now is the corners' tips against the hole, 0.2 of each corner.
        let left: f64 = held.bridges.iter().map(|b| b.hanging_mm2).sum();
        assert!(left < 0.2 * (16.0 - 4.0 * PI) + 0.05 && left > 0.0, "{left} of {:?}", held.bridges);
        assert!((hung.unsupported_mm2 - held.unsupported_mm2).abs() < 0.2, "{} and {}", hung.unsupported_mm2, held.unsupported_mm2);
    }

    /// The same block drawn counterbore up and printed that face down.
    #[test]
    fn the_steps_follow_the_way_the_body_prints() {
        let turned = |last: &str| {
            format!(
                r#"{{"units":"mm","root":7,"nodes":[
                {{"op":"cuboid","size":{{"x":20,"y":20,"z":10}}}},
                {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":5}}}},
                {{"op":"cylinder","r":4,"h":6}},
                {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":8}}}},
                {{"op":"cylinder","r":2,"h":20}},
                {{"op":"translate","child":4,"by":{{"x":0,"y":0,"z":5}}}},
                {{"op":"difference","base":1,"tools":[3,5],"blend":0}},
                {last}]}}"#
            )
        };
        let (plain, _) = measured(&turned(r#"{"op":"translate","child":6,"by":{"x":0,"y":0,"z":0}}"#), -DVec3::Z);
        let (stepped, held) = measured(&turned(r#"{"op":"bridge_holes","child":6,"layer":0.2,"up":{"x":0,"y":0,"z":-1}}"#), -DVec3::Z);
        let band = 2.0 * (2.0 * 12f64.sqrt() + 16.0 * 0.5f64.asin());
        assert!((plain - stepped - 0.2 * (band - 4.0 * PI) - 0.2 * (16.0 - 4.0 * PI)).abs() < VOLUME_NOISE_MM3, "took {}", plain - stepped);
        assert_eq!((held.face_count, held.bridges.len()), (8, 8), "{:?}", held.bridges);
        // As drawn its counterbore opens upward and nothing faces down over a hole.
        let as_drawn = refusal(&turned(r#"{"op":"bridge_holes","child":6,"layer":0.2}"#));
        assert!(as_drawn.contains("no hole to step over") && as_drawn.contains(".bridgeHoles({ up:"), "{as_drawn}");
    }

    /// A closed pocket 30 x 10 with an 8 x 2 slot along it. Strands laid the
    /// short way bridge 10 and the slot's step is 8 wide; the long way they
    /// would bridge 30. The short way takes an 8 x 10 band less the slot, and
    /// the square over a slot that fills its own box takes nothing.
    #[test]
    fn the_strands_run_the_way_that_bridges_shortest() {
        let pocketed = |last: &str| {
            format!(
                r#"{{"units":"mm","root":7,"nodes":[
                {{"op":"cuboid","size":{{"x":40,"y":20,"z":8}}}},
                {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":4}}}},
                {{"op":"cuboid","size":{{"x":30,"y":10,"z":4}},"tag":"pocket"}},
                {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":1}}}},
                {{"op":"cuboid","size":{{"x":8,"y":2,"z":10}},"tag":"slot"}},
                {{"op":"translate","child":4,"by":{{"x":3,"y":1,"z":6}}}},
                {{"op":"difference","base":1,"tools":[3,5],"blend":0}},
                {last}]}}"#
            )
        };
        let (plain, hung) = built(&pocketed(r#"{"op":"translate","child":6,"by":{"x":0,"y":0,"z":0}}"#));
        let (stepped, held) = built(&pocketed(r#"{"op":"bridge_holes","child":6,"layer":0.2}"#));
        assert!((plain - stepped - 0.2 * (8.0 * 10.0 - 8.0 * 2.0)).abs() < VOLUME_NOISE_MM3, "took {}", plain - stepped);
        // Unstepped, the best the ceiling does is strands the long way, and the slot stops a 2 mm band of them.
        assert!(hung.bridges.iter().any(|b| (b.hanging_mm2 - 2.0 * 22.0).abs() < 0.1), "{:?}", hung.bridges);
        assert!(held.bridges.iter().all(|b| b.hanging_mm2 < 1e-6) && held.bridges.len() == held.face_count, "{:?}", held.bridges);
        // The pocket's tag stays on what is left of its ceiling.
        assert!(held.bridges.iter().any(|b| b.tags.iter().any(|t| t == "pocket")), "{:?}", held.bridges);
    }

    /// `on` names a hole by its wall's tag or its ceiling's, and steps it as
    /// the call with no `on` does; a tag on neither is refused, naming the fix.
    #[test]
    fn on_steps_a_hole_its_wall_or_its_ceiling_names() {
        let (plain, _) = built(&counterbored(r#"{"op":"bridge_holes","child":6,"layer":0.2}"#));
        for on in ["hole", "counterbore"] {
            let (stepped, held) = built(&counterbored(&format!(r#"{{"op":"bridge_holes","child":6,"layer":0.2,"on":["{on}"]}}"#)));
            assert!((plain - stepped).abs() < VOLUME_NOISE_MM3 && held.bridges.len() == 8, "{on}: {} and {plain}", stepped);
        }
        let said = refusal(&counterbored(r#"{"op":"bridge_holes","child":6,"layer":0.2,"on":["block"]}"#));
        assert!(said.contains(r#""block" names 6 faces and no hole opening up out of a flat ceiling that faces down printed up +z"#), "{said}");
        let said = refusal(&counterbored(r#"{"op":"bridge_holes","child":6,"layer":0.2,"on":["hol"]}"#));
        assert!(said.contains(r#"names "hol", and no face here carries that tag"#) && said.contains("block, counterbore, hole"), "{said}");
    }

    /// Two holes side by side along the strands share one slot, so stepping
    /// one alone would cut through the other: refused, naming both.
    #[test]
    fn a_hole_whose_slot_runs_through_one_on_leaves_out_is_refused() {
        let twin = |on: &str| {
            format!(
                r#"{{"units":"mm","root":10,"nodes":[
                {{"op":"cuboid","size":{{"x":40,"y":20,"z":8}}}},
                {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":4}}}},
                {{"op":"cuboid","size":{{"x":30,"y":10,"z":4}},"tag":"pocket"}},
                {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":1}}}},
                {{"op":"cylinder","r":1,"h":10}},
                {{"op":"translate","child":4,"by":{{"x":0,"y":-2.5,"z":6}},"tag":"a"}},
                {{"op":"cylinder","r":1,"h":10}},
                {{"op":"translate","child":6,"by":{{"x":0,"y":2.5,"z":6}},"tag":"b"}},
                {{"op":"difference","base":1,"tools":[3,5,7],"blend":0}},
                {{"op":"bridge_holes","child":8,"layer":0.2{on}}},
                {{"op":"translate","child":9,"by":{{"x":0,"y":0,"z":0}}}}]}}"#
            )
        };
        let said = refusal(&twin(r#","on":["a"]"#));
        assert!(said.contains(r#"the slot over the hole "a" names at (0.00, -2.50, 3.00) runs through the hole at (0.00, 2.50, 3.00)"#), "{said}");
        assert!(said.contains(r#"name it too, by its tag "b", or step neither"#), "{said}");
        let (both, _) = built(&twin(r#","on":["a","b"]"#));
        let (every, _) = built(&twin(""));
        assert!((both - every).abs() < VOLUME_NOISE_MM3, "{both} and {every}");
    }

    /// A hole in the face the part stands on is no ceiling; a dimple 0.3 deep
    /// is not open for two layers; a roof 0.3 thick has no room for them.
    #[test]
    fn what_cannot_be_stepped_is_refused_by_name() {
        let bored = r#"{"units":"mm","root":5,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":10}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cylinder","r":2,"h":20},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":5}},
            {"op":"difference","base":1,"tools":[3],"blend":0},
            {"op":"bridge_holes","child":4,"layer":0.2}]}"#;
        let said = refusal(bored);
        assert!(said.contains("no hole to step over") && !said.contains("left as drawn"), "{said}");

        let roofed = |height: f64, hole: f64| {
            format!(
                r#"{{"units":"mm","root":7,"nodes":[
                {{"op":"cuboid","size":{{"x":20,"y":20,"z":{height}}}}},
                {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":{}}}}},
                {{"op":"cylinder","r":4,"h":6}},
                {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":2}}}},
                {{"op":"cylinder","r":2,"h":{hole}}},
                {{"op":"translate","child":4,"by":{{"x":0,"y":0,"z":5}}}},
                {{"op":"difference","base":1,"tools":[3,5],"blend":0}},
                {{"op":"bridge_holes","child":6,"layer":0.2}}]}}"#,
                height / 2.0
            )
        };
        for shallow in [roofed(10.0, 0.6), roofed(5.3, 20.0)] {
            let said = refusal(&shallow);
            assert!(said.contains("1 hole(s) in a ceiling were left as drawn") && said.contains("0.4 mm, two layers"), "{said}");
        }
        let said = refusal(&counterbored(r#"{"op":"bridge_holes","child":6,"layer":3}"#));
        assert!(said.contains("layer height"), "{said}");
    }
}
