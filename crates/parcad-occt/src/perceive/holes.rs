//! The round holes of a finished part, found by their circular rims.

use super::{Body, SURFACE_TOLERANCE_MM};
use crate::backend::{box_gap, hole_rims, HoleRim};
use crate::protocol::HoleMeasure;
use anyhow::{bail, Result};
use glam::DVec3;
use opencascade::primitives::{Edge, Face, NearestBoundary, PointState, Shape, SolidProbe, Wire};

/// Two rims of one hole agree on radius and axis line to within this, mm.
const SAME_RIM_MM: f64 = 1e-3;
/// How far short of each rim a plug between two of them stops, mm: more than
/// the kernel's tolerance, and less than half of [`SAME_RIM_MM`].
const SHORT_OF_RIM_MM: f64 = 2.5e-4;
/// How far past a hole's outermost rim an end is tested, mm: beyond the rim
/// so a chamfer or round on it reads as open.
const HOLE_END_STEP_MM: f64 = 0.05;
/// How far out toward its wall, as a fraction of its radius, a hole is
/// tested: a counterbore's floor is material there, not the bore below it.
const BESIDE_WALL: f64 = 0.99;
/// How much nearer the axis than the wall a face past the rim must be to be a
/// floor closing in, mm: a ball does so by 4e-4 in a Ø6 hole at
/// [`HOLE_END_STEP_MM`], and a wall that goes straight on by nothing.
const CLOSES_IN_MM: f64 = 1e-5;

/// Every round hole in one solid body: rims of one radius on one axis line,
/// parted where material stands between two of them, and each end of what is
/// left tested for material just past it.
pub(super) fn find_holes_of_body(body: &Body) -> Result<Vec<HoleMeasure>> {
    if body.surface {
        return Ok(Vec::new());
    }
    let mut lines: Vec<RimLine> = Vec::new();
    for rim in hole_rims(body.shape)? {
        match lines.iter_mut().find(|line| line.takes(&rim)) {
            Some(line) => line.push(rim),
            None => lines.push(RimLine::from_rim(rim)),
        }
    }
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut solid = Solid::of(body.shape);
    for line in lines {
        out.extend(line.holes(body.name, &mut solid)?);
    }
    Ok(out)
}

/// Every round hole in the solid bodies.
#[allow(dead_code)]
pub(super) fn find_holes(bodies: &[Body]) -> Result<Vec<HoleMeasure>> {
    let mut out = Vec::new();
    for body in bodies {
        out.extend(find_holes_of_body(body)?);
    }
    Ok(out)
}

/// A body held ready for the questions its holes ask. Each asked of the bare
/// shape loads every face again: 3 ms a point on a box of 200 holes, 0.2 here.
struct Solid<'a> {
    shape: &'a Shape,
    probe: SolidProbe,
    nearest: NearestBoundary,
    /// Every face in its box, once two walls stand on one line.
    faces: Option<Vec<(Shape, Option<(DVec3, DVec3)>)>>,
}

impl<'a> Solid<'a> {
    fn of(shape: &'a Shape) -> Self {
        Self { shape, probe: shape.solid_probe(), nearest: shape.nearest_boundary(), faces: None }
    }

    fn is_open(&mut self, p: DVec3) -> bool {
        self.probe.classify_points(&[p], SURFACE_TOLERANCE_MM) == [PointState::Outside]
    }

    /// Whether any face touches `tool`; `None` where the kernel could not
    /// measure one that may. A face whose box is clear of it is not asked.
    fn touches(&mut self, tool: &Shape) -> Option<bool> {
        let shape = self.shape;
        let faces = self.faces.get_or_insert_with(|| {
            let boxed = |face| {
                let face = Shape::from(face);
                let bounds = face.bounds_enclosing();
                (face, bounds)
            };
            shape.faces().map(boxed).collect()
        });
        let around = tool.bounds_enclosing()?;
        for (face, bounds) in faces {
            if bounds.is_some_and(|bounds| box_gap(bounds, around) > SURFACE_TOLERANCE_MM) {
                continue;
            }
            if face.least_distance_to(tool)?.0 <= SURFACE_TOLERANCE_MM {
                return Some(true);
            }
        }
        Some(false)
    }
}

/// The rims of one radius on one axis line, as they are found: the first
/// rim's centre is the origin and the others are placed along the axis from it.
struct RimLine {
    origin: DVec3,
    /// The first rim's normal, turned so its largest component is positive:
    /// two rims of one hole face opposite ways.
    axis: DVec3,
    radius: f64,
    /// Where each rim is along the axis, and the faces that wall it.
    rims: Vec<(f64, Vec<usize>)>,
}

impl RimLine {
    fn from_rim(rim: HoleRim) -> Self {
        let leading = rim.axis.to_array().into_iter().fold(0.0_f64, |best, c| if c.abs() > best.abs() { c } else { best });
        Self {
            origin: rim.centre,
            axis: if leading < 0.0 { -rim.axis } else { rim.axis },
            radius: rim.radius,
            rims: vec![(0.0, rim.walls)],
        }
    }

    fn takes(&self, rim: &HoleRim) -> bool {
        let off = rim.centre - self.origin;
        (self.radius - rim.radius).abs() <= SAME_RIM_MM
            && self.axis.dot(rim.axis).abs() >= 1.0 - 1e-6
            && (off - self.axis * off.dot(self.axis)).length() <= SAME_RIM_MM
    }

    fn push(&mut self, rim: HoleRim) {
        self.rims.push(((rim.centre - self.origin).dot(self.axis), rim.walls));
    }

    /// Whether a plug just under the hole's width stands in the open all the
    /// way from one rim to the other. Where no face comes into the plug it is
    /// all in material or all out of it, so its middle answers for the whole.
    /// It stops short of both rims: the faces those are on are not between them.
    fn clear_between(&self, from: f64, to: f64, solid: &mut Solid) -> Result<bool> {
        if to - from <= SAME_RIM_MM {
            return Ok(true);
        }
        let middle = self.origin + self.axis * ((from + to) / 2.0);
        if !solid.is_open(middle) {
            return Ok(false);
        }
        let base = self.origin + self.axis * (from + SHORT_OF_RIM_MM);
        let round = Edge::circle(base, self.axis, self.radius * BESIDE_WALL);
        let plug = Face::from_wire(&Wire::from_edges([&round])).extrude(self.axis * (to - from - 2.0 * SHORT_OF_RIM_MM));
        let Some(met) = solid.touches(&plug.into()) else {
            let [x, y, z] = middle.to_array().map(|v| (v * 100.0).round() / 100.0);
            bail!(
                "the kernel could not measure what stands between the two Ø{:.2} rims either side of ({x}, {y}, {z}), so \
                 whether they are one hole is not known; check them with `feature` on the cutters' tags instead of `holes`",
                2.0 * self.radius
            );
        };
        Ok(!met)
    }

    /// Whether the hole is open past its outermost rim at `t`, `outward` being
    /// the axis or its opposite. The rim is a whole circle, so what meets it is
    /// alike all the way round and four places tell. Just past it a flat floor
    /// is material, and one that closes in by degrees, a ball's or a drill's,
    /// has its surface nearer the axis than the wall was.
    fn open_past(&self, t: f64, outward: DVec3, solid: &mut Solid) -> bool {
        let (u, v) = self.axis.any_orthonormal_pair();
        let past = self.origin + self.axis * t + outward * HOLE_END_STEP_MM;
        let off_wall = (self.radius * (1.0 - BESIDE_WALL)).min(HOLE_END_STEP_MM);
        [u, -u, v, -v].into_iter().all(|way| {
            let beside = past + way * (self.radius - off_wall);
            let closes_in = |at: DVec3| {
                let from_rim = at - past;
                from_rim.dot(way) < self.radius - CLOSES_IN_MM && from_rim.dot(outward) > CLOSES_IN_MM - HOLE_END_STEP_MM
            };
            solid.is_open(beside)
                && !solid.nearest.nearest_within(beside, 2.0 * HOLE_END_STEP_MM).is_some_and(|met| closes_in(met.point))
        })
    }

    /// The line's holes, in order along it. A new one starts where the next
    /// rim shares no wall with the last and material stands between the two:
    /// what one drill cannot have made in one pass.
    fn holes(mut self, body: Option<&str>, solid: &mut Solid) -> Result<Vec<HoleMeasure>> {
        self.rims.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut spans: Vec<[f64; 2]> = vec![[self.rims[0].0; 2]];
        for pair in self.rims.windows(2) {
            let ([(from, last), (to, next)], Some(span)) = (pair, spans.last_mut()) else { continue };
            let one_wall = next.iter().any(|face| last.contains(face));
            if one_wall || self.clear_between(*from, *to, solid)? {
                span[1] = *to;
            } else {
                spans.push([*to; 2]);
            }
        }
        Ok(spans.into_iter().map(|[lo, hi]| self.measure(lo, hi, body, solid)).collect())
    }

    fn measure(&self, lo: f64, hi: f64, body: Option<&str>, solid: &mut Solid) -> HoleMeasure {
        let both_open = self.open_past(hi, self.axis, solid) && self.open_past(lo, -self.axis, solid);
        HoleMeasure {
            diameter_mm: 2.0 * self.radius,
            axis: self.axis.to_array(),
            center: (self.origin + self.axis * ((lo + hi) / 2.0)).to_array(),
            length_mm: hi - lo,
            // One rim with material past it is a floor; with none, the other end was not seen.
            through: (hi - lo > SAME_RIM_MM || !both_open).then_some(both_open),
            body: body.map(str::to_owned),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{bodies_of, perceive};
    use crate::backend::build_part;
    use crate::protocol::{HoleMeasure, Perceive};
    use parcad_core::graph::Doc;

    fn measured(json: &str) -> Vec<HoleMeasure> {
        let doc: Doc = serde_json::from_str(json).unwrap();
        let part = build_part(&doc).unwrap();
        perceive(&bodies_of(&part), &Perceive { holes: true, ..Default::default() }).unwrap().holes
    }

    /// To the micron, and -0 read as 0.
    fn micron(v: f64) -> f64 {
        (v * 1000.0).round() / 1000.0 + 0.0
    }

    /// A 40 × 40 × 10 block with every kind of hole a request names: a Ø6
    /// through, a Ø4 blind 5 deep, a Ø6 through under a Ø11 counterbore 3
    /// deep, and a Ø3 cross hole along x. Each is measured where the graph
    /// puts it, the counterbore as a blind Ø11 above a through Ø6.
    #[test]
    fn holes_are_found_by_their_rims_and_their_ends_say_whether_they_go_through() {
        let mut found = measured(
            r#"{"units":"mm","root":11,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":1,"by":{"x":-10,"y":-10,"z":0}},
            {"op":"cylinder","r":2,"h":10},
            {"op":"translate","child":3,"by":{"x":10,"y":-10,"z":5}},
            {"op":"translate","child":1,"by":{"x":10,"y":10,"z":0}},
            {"op":"cylinder","r":5.5,"h":6},
            {"op":"translate","child":6,"by":{"x":10,"y":10,"z":5}},
            {"op":"cylinder","r":1.5,"h":60},
            {"op":"rotate","child":8,"axis":{"x":0,"y":1,"z":0},"degrees":90},
            {"op":"translate","child":9,"by":{"x":0,"y":0,"z":0}},
            {"op":"difference","base":0,"tools":[2,4,5,7,10],"blend":0}]}"#,
        );
        found.sort_by(|a, b| a.diameter_mm.total_cmp(&b.diameter_mm).then(a.center[0].total_cmp(&b.center[0])));
        let seen: Vec<(f64, [f64; 3], [f64; 3], f64, Option<bool>)> = found
            .iter()
            .map(|h| (micron(h.diameter_mm), h.axis.map(micron), h.center.map(micron), micron(h.length_mm), h.through))
            .collect();
        assert_eq!(
            seen,
            [
                (3.0, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], 40.0, Some(true)),
                (4.0, [0.0, 0.0, 1.0], [10.0, -10.0, 2.5], 5.0, Some(false)),
                (6.0, [0.0, 0.0, 1.0], [-10.0, -10.0, 0.0], 10.0, Some(true)),
                (6.0, [0.0, 0.0, 1.0], [10.0, 10.0, -1.5], 7.0, Some(true)),
                (11.0, [0.0, 0.0, 1.0], [10.0, 10.0, 3.5], 3.0, Some(false)),
            ]
        );
    }

    /// Diameter, centre, length and whether it goes through, to the micron,
    /// least diameter first and then along the axis.
    fn holes_of(json: &str) -> Vec<(f64, [f64; 3], f64, Option<bool>)> {
        let mut found: Vec<_> = measured(json)
            .iter()
            .map(|h| (micron(h.diameter_mm), h.center.map(micron), micron(h.length_mm), h.through))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1[2].total_cmp(&b.1[2])));
        found
    }

    /// A 40 × 40 × 20 block drilled Ø6 from both ends on one axis, 5 deep
    /// each: 10 mm of solid lies between the floors, so they are two blind
    /// holes, and no Ø6 goes through.
    #[test]
    fn holes_drilled_from_opposite_ends_are_two_where_solid_lies_between() {
        assert_eq!(
            holes_of(
                r#"{"units":"mm","root":4,"nodes":[
                {"op":"cuboid","size":{"x":40,"y":40,"z":20}},
                {"op":"cylinder","r":3,"h":10},
                {"op":"translate","child":1,"by":{"x":0,"y":0,"z":10}},
                {"op":"translate","child":1,"by":{"x":0,"y":0,"z":-10}},
                {"op":"difference","base":0,"tools":[2,3],"blend":0}]}"#
            ),
            [(6.0, [0.0, 0.0, -7.5], 5.0, Some(false)), (6.0, [0.0, 0.0, 7.5], 5.0, Some(false))]
        );
    }

    /// A Ø6 through hole counterbored Ø11 from both faces, 3 deep each: the
    /// two Ø11 are blind, one at each end, and only the Ø6 goes through.
    #[test]
    fn a_counterbore_at_each_end_is_two_blind_holes_over_one_through() {
        assert_eq!(
            holes_of(
                r#"{"units":"mm","root":5,"nodes":[
                {"op":"cuboid","size":{"x":40,"y":40,"z":20}},
                {"op":"cylinder","r":3,"h":40},
                {"op":"cylinder","r":5.5,"h":6},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":10}},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":-10}},
                {"op":"difference","base":0,"tools":[1,3,4],"blend":0}]}"#
            ),
            [
                (6.0, [0.0, 0.0, 0.0], 14.0, Some(true)),
                (11.0, [0.0, 0.0, -8.5], 3.0, Some(false)),
                (11.0, [0.0, 0.0, 8.5], 3.0, Some(false)),
            ]
        );
    }

    /// One Ø6 drill through both walls of a hollow box is one hole, as long
    /// as its walls are apart by air alone. A 2 mm shelf across the hollow,
    /// clear of both walls, stops the drill: then each wall has its own.
    #[test]
    fn a_hole_through_both_walls_of_a_box_is_one_until_a_shelf_stands_between() {
        let walls = r#"{"op":"cuboid","size":{"x":40,"y":40,"z":30}},
            {"op":"cuboid","size":{"x":60,"y":34,"z":24}},
            {"op":"cylinder","r":3,"h":60},
            {"op":"difference","base":0,"tools":[1,2],"blend":0}"#;
        assert_eq!(
            holes_of(&format!(r#"{{"units":"mm","root":3,"nodes":[{walls}]}}"#)),
            [(6.0, [0.0, 0.0, 0.0], 30.0, Some(true))]
        );
        assert_eq!(
            holes_of(&format!(
                r#"{{"units":"mm","root":5,"nodes":[{walls},
                {{"op":"cuboid","size":{{"x":40,"y":40,"z":2}}}},
                {{"op":"union","children":[3,4],"blend":0}}]}}"#
            )),
            [(6.0, [0.0, 0.0, -13.5], 3.0, Some(true)), (6.0, [0.0, 0.0, 13.5], 3.0, Some(true))]
        );
    }

    /// Two flat-bottomed holes bored into a round bar from opposite sides
    /// have one circular rim each, the floor: the mouth is on the bar's
    /// round. Each is blind, because its floor is.
    #[test]
    fn a_hole_whose_only_rim_is_its_floor_is_blind() {
        assert_eq!(
            holes_of(
                r#"{"units":"mm","root":5,"nodes":[
                {"op":"cylinder","r":10,"h":40},
                {"op":"rotate","child":0,"axis":{"x":0,"y":1,"z":0},"degrees":90},
                {"op":"cylinder","r":2,"h":20},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":14}},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":-14}},
                {"op":"difference","base":1,"tools":[3,4],"blend":0}]}"#
            ),
            [(4.0, [0.0, 0.0, -4.0], 0.0, Some(false)), (4.0, [0.0, 0.0, 4.0], 0.0, Some(false))]
        );
    }

    /// A ball-nosed cutter and a drill's point leave a floor that closes in
    /// from the wall by degrees: still a floor, from either end.
    #[test]
    fn a_floor_that_is_not_flat_is_a_floor() {
        // Each a Ø6 cutter, its shank from z = 0 up and its tip below.
        let ball = r#"{"op":"revolve","profile":[[0,-3],{"through":[2.121320343559643,-2.121320343559643]},[3,0],[3,20],[0,20]]}"#;
        let drill = r#"{"op":"revolve","profile":[[0,-1.8],[3,0],[3,20],[0,20]]}"#;
        let spike = r#"{"op":"revolve","profile":[[0,-9],[3,0],[3,20],[0,20]]}"#;
        for cutter in [ball, drill, spike] {
            let found = holes_of(&format!(
                r#"{{"units":"mm","root":4,"nodes":[
                {{"op":"cuboid","size":{{"x":40,"y":40,"z":40}}}},
                {cutter},
                {{"op":"translate","child":1,"by":{{"x":0,"y":0,"z":12}}}},
                {{"op":"rotate","child":2,"axis":{{"x":1,"y":0,"z":0}},"degrees":180}},
                {{"op":"difference","base":0,"tools":[2,3],"blend":0}}]}}"#
            ));
            assert_eq!(
                found,
                [(6.0, [0.0, 0.0, -16.0], 8.0, Some(false)), (6.0, [0.0, 0.0, 16.0], 8.0, Some(false))],
                "{cutter}"
            );
        }
    }

    /// A chamfered mouth is open, and so is a wall with a shelf close behind
    /// it: the space past the rim is wider than the hole.
    #[test]
    fn a_mouth_into_a_wider_space_is_open() {
        let chamfered = holes_of(
            r#"{"units":"mm","root":2,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"revolve","profile":[[0,-20],[3,-20],[3,4],[4,5],[4,20],[0,20]]},
            {"op":"difference","base":0,"tools":[1],"blend":0}]}"#,
        );
        assert_eq!(chamfered[0], (6.0, [0.0, 0.0, -0.5], 9.0, Some(true)));
        // 3 mm walls and a gap of 0.4 to the core each side.
        let cored = holes_of(
            r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":30}},
            {"op":"cuboid","size":{"x":60,"y":34,"z":24}},
            {"op":"cylinder","r":3,"h":60},
            {"op":"difference","base":0,"tools":[1,2],"blend":0},
            {"op":"cuboid","size":{"x":40,"y":40,"z":23.2}},
            {"op":"translate","child":4,"by":{"x":0,"y":0,"z":0}},
            {"op":"union","children":[3,5],"blend":0}]}"#,
        );
        assert_eq!(cored, [(6.0, [0.0, 0.0, -13.5], 3.0, Some(true)), (6.0, [0.0, 0.0, 13.5], 3.0, Some(true))]);
    }

    /// A rib across the axis between two walls parts their holes as a shelf
    /// does, however thin it is and whatever way it runs: 0.3 mm, at eleven
    /// angles, on a part that itself leans off every model axis.
    #[test]
    fn a_thin_rib_at_any_angle_parts_the_holes_beside_it() {
        for step in 0..11 {
            let degrees = 11.25 * f64::from(step);
            let found = measured(&format!(
                r#"{{"units":"mm","root":7,"nodes":[
                {{"op":"cuboid","size":{{"x":40,"y":40,"z":30}}}},
                {{"op":"cuboid","size":{{"x":60,"y":34,"z":24}}}},
                {{"op":"cylinder","r":3,"h":60}},
                {{"op":"difference","base":0,"tools":[1,2],"blend":0}},
                {{"op":"cuboid","size":{{"x":50,"y":0.3,"z":2}}}},
                {{"op":"rotate","child":4,"axis":{{"x":0,"y":0,"z":1}},"degrees":{degrees}}},
                {{"op":"union","children":[3,5],"blend":0}},
                {{"op":"rotate","child":6,"axis":{{"x":1,"y":2,"z":0.5}},"degrees":33}}]}}"#
            ));
            let seen: Vec<_> = found.iter().map(|h| (micron(h.diameter_mm), micron(h.length_mm), h.through)).collect();
            assert_eq!(seen, [(6.0, 3.0, Some(true)); 2], "at {degrees} degrees");
        }
    }

    /// A detent standing out of a hole's wall leaves the wall one face, and
    /// the hole one hole.
    #[test]
    fn a_bump_on_the_wall_leaves_a_hole_whole() {
        assert_eq!(
            holes_of(
                r#"{"units":"mm","root":5,"nodes":[
                {"op":"cuboid","size":{"x":40,"y":40,"z":20}},
                {"op":"cylinder","r":3,"h":40},
                {"op":"difference","base":0,"tools":[1],"blend":0},
                {"op":"cuboid","size":{"x":2,"y":1,"z":1}},
                {"op":"translate","child":3,"by":{"x":3.5,"y":0,"z":0}},
                {"op":"union","children":[2,4],"blend":0}]}"#
            ),
            [(6.0, [0.0, 0.0, 0.0], 20.0, Some(true))]
        );
    }
}
