//! Teardrop holes: a round hole lying on its side as printed, its roof
//! replaced by two sides at 45° tangent to the circle that meet in a point
//! over it, or end on a flat at the hole's own top. The RepRap teardrop and
//! its truncated form (BOSL2 `teardrop2d` with `cap_h = r`, NopSCADlib's
//! `truncate`). Found on the solid like `stepped.rs`, never asked of the
//! script: docs/GOTCHAS.md, "A teardrop is cut where the solid says".

use crate::perceive::describe_faces;
use crate::stepped::outward;
use glam::DVec3;
use opencascade::primitives::{Edge, Face, PointState, Shape, SolidProbe, Wire};

/// How square to `up` a hole's axis must lie.
const LYING: f64 = 1e-9;
/// How far a probe sits off a surface it tests.
const NUDGE_MM: f64 = 0.01;
/// How near two axes, radii or stretches are the same.
const SAME_MM: f64 = 1e-6;
/// How far a hole's sampled boundary may stray from its edges.
const OUTLINE_DEFLECTION_MM: f64 = 0.01;
/// How far past an open end of a hole its teardrop runs, so no tool ends on a face.
const BEYOND_MM: f64 = 1.0;
/// Stations along a hole where its roof and the material over it are probed.
const STATIONS: usize = 5;

/// What to cut, and what was looked at to decide it.
#[derive(Default)]
pub(crate) struct Teardrops {
    /// One prism per hole: the teardrop's whole outline, the hole's circle included.
    pub tools: Vec<Shape>,
    /// The most those can take from the solid: each one's point over its
    /// circle, along its whole length.
    pub takes_at_most_mm3: f64,
    /// Holes lying on their side with a roof to point.
    pub holes: usize,
    /// Holes left as drawn, each where its roof is: too little material over
    /// it for the point.
    pub left: Vec<DVec3>,
}

/// A round hole on its side: the point of its axis nearest the origin, the axis, its radius and how far it runs along that axis.
struct Bore {
    centre: DVec3,
    axis: DVec3,
    radius: f64,
    along: [f64; 2],
}

/// The teardrop over every round hole of `shape` whose axis lies square to
/// `up`, a unit vector: pointed, or `flat` at the top of the hole.
pub(crate) fn teardrops(shape: &Shape, up: DVec3, flat: bool) -> Teardrops {
    let described = describe_faces(shape);
    let mut bores: Vec<Bore> = Vec::new();
    for (face, summary) in shape.faces().zip(&described) {
        let (Some(direction), Some(radius)) = (summary.surface.direction, summary.surface.radius) else { continue };
        let axis = DVec3::from(direction);
        if summary.surface.kind != "cylinder" || axis.dot(up).abs() > LYING || !(radius > 0.0) {
            continue;
        }
        let axis = if axis.max_element() + axis.min_element() < 0.0 { -axis } else { axis };
        let Some(bore) = hollow(&face, axis, radius) else { continue };
        let joins = |other: &&mut Bore| {
            other.axis.dot(bore.axis) > 1.0 - LYING
                && (other.radius - bore.radius).abs() <= SAME_MM
                && (other.centre - bore.centre).length() <= SAME_MM
                && other.along[0] <= bore.along[1] + SAME_MM
                && bore.along[0] <= other.along[1] + SAME_MM
        };
        match bores.iter_mut().find(joins) {
            Some(other) => other.along = [other.along[0].min(bore.along[0]), other.along[1].max(bore.along[1])],
            None => bores.push(bore),
        }
    }

    let mut probe = shape.solid_probe();
    let mut found = Teardrops::default();
    for bore in &bores {
        let outline = Outline::of(bore, up, flat);
        let stations: Vec<f64> = (1..=STATIONS).map(|k| bore.along[0] + (bore.along[1] - bore.along[0]) * k as f64 / (STATIONS + 1) as f64).collect();
        let Some(roofed) = roofed(&mut probe, bore, up, &stations) else { continue };
        found.holes += 1;
        let over: Vec<DVec3> = roofed.iter().flat_map(|t| outline.inside_point(bore.axis * *t)).collect();
        if probe.classify_points(&over, 1e-4).iter().any(|state| *state != PointState::Inside) {
            found.left.push(bore.centre + bore.axis * 0.5 * (bore.along[0] + bore.along[1]) + up * bore.radius);
            continue;
        }
        // An end with air past it is open: the tool runs on through it.
        let mut open = |t: f64, out: f64| probe.classify_points(&[bore.centre + bore.axis * (t + out * NUDGE_MM)], 1e-4) == [PointState::Outside];
        let from = if open(bore.along[0], -1.0) { bore.along[0] - BEYOND_MM } else { bore.along[0] };
        let to = if open(bore.along[1], 1.0) { bore.along[1] + BEYOND_MM } else { bore.along[1] };
        found.takes_at_most_mm3 += outline.point_area() * (to - from);
        found.tools.push(outline.prism(bore.axis * from, bore.axis * (to - from)));
    }
    found
}

/// The distance of `point` from the line through `centre` along `axis`.
fn off_axis(centre: DVec3, axis: DVec3, point: DVec3) -> f64 {
    let d = point - centre;
    (d - axis * d.dot(axis)).length()
}

/// The hole `face` bounds, when it is a cylinder seen from inside: its axis
/// one radius along the face's outward normal from every point of it.
fn hollow(face: &Face, axis: DVec3, radius: f64) -> Option<Bore> {
    let points: Vec<DVec3> = face.edges().flat_map(|edge| edge.approximation_within(OUTLINE_DEFLECTION_MM).collect::<Vec<_>>()).collect();
    let first = *points.first()?;
    // `normal_at` is the surface's own derivative cross product, not a unit vector.
    let centre = first + face.normal_at(first).normalize_or_zero() * radius;
    if points.iter().any(|p| (off_axis(centre, axis, *p) - radius).abs() > 1e3 * SAME_MM) {
        return None;
    }
    // The axis's nearest point to the origin, so stretches along one hole compare.
    let centre = centre - axis * centre.dot(axis);
    let (low, high) = points.iter().map(|p| (*p - centre).dot(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    (high - low > SAME_MM).then_some(Bore { centre, axis, radius, along: [low, high] })
}

/// The stations where the hole has its whole roof, 45° each side of its
/// top: air just under its top and material just outside the circle. None unless
/// the hole is open at every station and roofed at one; where another hole
/// crosses it the roof is gone, and the teardrop runs on through.
fn roofed(probe: &mut SolidProbe, bore: &Bore, up: DVec3, stations: &[f64]) -> Option<Vec<f64>> {
    let side = bore.axis.cross(up).normalize();
    let angles = [-45.0f64, 0.0, 45.0];
    let mut air = Vec::new();
    let mut material = Vec::new();
    for t in stations {
        for degrees in angles {
            let out = side * degrees.to_radians().sin() + up * degrees.to_radians().cos();
            let at = bore.centre + bore.axis * *t;
            if degrees == 0.0 {
                air.push(at + out * (bore.radius - NUDGE_MM));
            }
            material.push(at + out * (bore.radius + NUDGE_MM));
        }
    }
    if probe.classify_points(&air, 1e-4).iter().any(|state| *state != PointState::Outside) {
        return None;
    }
    let held = probe.classify_points(&material, 1e-4);
    let whole: Vec<f64> = stations
        .iter()
        .zip(held.chunks(angles.len()))
        .filter(|(_, ring)| ring.iter().all(|state| *state == PointState::Inside))
        .map(|(t, _)| *t)
        .collect();
    (!whole.is_empty()).then_some(whole)
}

/// A teardrop's outline across its hole: the circle from one tangent point
/// round under the hole to the other, then the sides up to the point or the flat.
struct Outline {
    centre: DVec3,
    up: DVec3,
    side: DVec3,
    radius: f64,
    flat: bool,
}

impl Outline {
    fn of(bore: &Bore, up: DVec3, flat: bool) -> Self {
        Self { centre: bore.centre, up, side: bore.axis.cross(up).normalize(), radius: bore.radius, flat }
    }

    fn at(&self, across: f64, high: f64) -> DVec3 {
        self.centre + self.side * across + self.up * high
    }

    /// The corners above the tangent points, left to right: the point, or the flat's two ends.
    fn top(&self) -> Vec<DVec3> {
        let r = self.radius;
        if self.flat {
            let half = r * std::f64::consts::FRAC_PI_8.tan();
            vec![self.at(-half, r), self.at(half, r)]
        } else {
            vec![self.at(0.0, r * std::f64::consts::SQRT_2)]
        }
    }

    /// What the outline adds over the circle, mm²: r²(1 - π/4) to the point, less the triangle the flat cuts off.
    fn point_area(&self) -> f64 {
        let r = self.radius;
        let pointed = r * r * (1.0 - std::f64::consts::FRAC_PI_4);
        if self.flat { pointed - r * r * (std::f64::consts::SQRT_2 - 1.0).powi(2) } else { pointed }
    }

    /// Points just inside what the outline adds, `shift` along the hole: in material when the roof has room for it.
    fn inside_point(&self, shift: DVec3) -> Vec<DVec3> {
        let r = self.radius;
        let tangent = r * std::f64::consts::FRAC_1_SQRT_2;
        let top = self.top();
        // Each side from its tangent point up, never the flat: a flat's middle touches the circle.
        let sides = [(self.at(-tangent, tangent), top[0]), (self.at(tangent, tangent), top[top.len() - 1])];
        let mut points = Vec::new();
        for (from, to) in sides {
            // Just short of the top, where the roof over it is thinnest.
            let on = from + (to - from) * 0.95;
            // Toward the hole's axis, off the side and into what is cut.
            points.push(shift + on + (self.centre - on).normalize() * NUDGE_MM);
        }
        points
    }

    /// The outline swept `length` along the hole from `start`.
    fn prism(&self, start: DVec3, length: DVec3) -> Shape {
        let r = self.radius;
        let tangent = r * std::f64::consts::FRAC_1_SQRT_2;
        let (left, right) = (self.at(-tangent, tangent) + start, self.at(tangent, tangent) + start);
        let mut edges = vec![Edge::arc(right, self.at(0.0, -r) + start, left)];
        let mut corners = vec![left];
        corners.extend(self.top().into_iter().map(|p| p + start));
        corners.push(right);
        edges.extend(corners.windows(2).map(|pair| Edge::segment(pair[0], pair[1])));
        outward(Shape::from(Face::from_wire(&Wire::from_edges(edges.iter())).extrude(length)))
    }
}

#[cfg(test)]
mod tests {
    use crate::backend::build_part;
    use crate::overhang::overhang;
    use parcad_core::brief::OverhangAngle;
    use crate::perceive::Body;
    use crate::protocol::Overhang;
    use glam::DVec3;
    use parcad_core::graph::Doc;
    use std::f64::consts::{FRAC_PI_4, SQRT_2};

    /// What two volume integrals of a part this size may differ by: over the merged 270° bore, area and edges exact, it reads 1.6e-5 off.
    const VOLUME_NOISE_MM3: f64 = 1e-4;

    /// A 20 x 12 x 16 block on the bed with a Ø`2r` hole along x through it,
    /// its axis 8 up; `last` is the node the part ends on, its child node 4.
    fn bored(r: f64, height: f64, last: &str) -> String {
        format!(
            r#"{{"units":"mm","root":5,"nodes":[
            {{"op":"cuboid","size":{{"x":20,"y":12,"z":{height}}},"tag":"block"}},
            {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":{}}}}},
            {{"op":"cylinder","r":{r},"h":22,"tag":"pin"}},
            {{"op":"rotate","child":2,"axis":{{"x":0,"y":1,"z":0}},"degrees":90}},
            {{"op":"difference","base":1,"tools":[6],"blend":0}},
            {last},
            {{"op":"translate","child":3,"by":{{"x":0,"y":0,"z":8}}}}]}}"#,
            height / 2.0
        )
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
        (part.shape.signed_volume(), overhang(&body, &mesh, &faces, up, false, OverhangAngle::DEFAULT.deg))
    }

    fn refusal(json: &str) -> String {
        let doc: Doc = serde_json::from_str(json).unwrap();
        build_part(&doc).err().expect("refused").to_string()
    }

    const AS_DRAWN: &str = r#"{"op":"translate","child":4,"by":{"x":0,"y":0,"z":0}}"#;

    /// The point takes r²(1 - π/4) of the cross-section along the hole's 20
    /// mm; its two sides lie at 45°, on the threshold, and nothing faces down.
    /// As drawn, the roof faces down 45° each side of its top, and the check
    /// measured the teardrop it offers the same way.
    #[test]
    fn a_hole_on_its_side_is_pointed_and_its_sides_lie_on_the_threshold() {
        let r = 2.25;
        let (plain, roof) = measured(&bored(r, 16.0, AS_DRAWN), DVec3::Z);
        let (pointed, after) = measured(&bored(r, 16.0, r#"{"op":"teardrop_holes","child":4}"#), DVec3::Z);
        let takes = r * r * (1.0 - FRAC_PI_4) * 20.0;
        assert!((plain - pointed - takes).abs() < VOLUME_NOISE_MM3, "took {} for {takes}", plain - pointed);
        assert_eq!((after.unsupported_mm2, after.face_count, after.teardrop.as_ref()), (0.0, 0, None), "{after:?}");
        // The roof as the mesh samples it: about r·π/2 along the hole.
        assert!((roof.unsupported_mm2 - r * FRAC_PI_4 * 2.0 * 20.0).abs() < 1.0, "{roof:?}");
        let offered = roof.teardrop.as_ref().expect("the roof is offered a teardrop");
        assert_eq!((offered.holes, offered.unsupported_mm2), (1, 0.0), "{offered:?}");
    }

    /// Flat, the sides end at the hole's top on a flat 2r·tan 22.5° wide: a
    /// ceiling the two sides hold, bridged whole.
    #[test]
    fn a_flat_teardrop_ends_on_a_bridge_at_the_top_of_the_hole() {
        let r = 2.25;
        let (plain, _) = measured(&bored(r, 16.0, AS_DRAWN), DVec3::Z);
        let (cut, after) = measured(&bored(r, 16.0, r#"{"op":"teardrop_holes","child":4,"flat":true}"#), DVec3::Z);
        let takes = r * r * (1.0 - FRAC_PI_4 - (SQRT_2 - 1.0).powi(2)) * 20.0;
        assert!((plain - cut - takes).abs() < VOLUME_NOISE_MM3, "took {} for {takes}", plain - cut);
        let width = 2.0 * r * (SQRT_2 - 1.0);
        assert!((after.unsupported_mm2 - width * 20.0).abs() < 1e-6 && after.face_count == 1, "{after:?}");
        assert_eq!(after.bridges.len(), 1, "{:?}", after.bridges);
        let bridge = &after.bridges[0];
        assert!((bridge.span_mm - width).abs() < 1e-6 && bridge.hanging_mm2 == 0.0, "{bridge:?}");
    }

    /// Under a roof 0.5 over the hole the point, r·0.41 = 0.92 high, would
    /// break through: it is refused, naming the flat, which fits.
    #[test]
    fn a_roof_too_thin_for_the_point_is_refused_naming_the_flat() {
        let thin = |last: &str| bored(2.25, 8.0 + 2.25 + 0.5, last);
        let said = refusal(&thin(r#"{"op":"teardrop_holes","child":4}"#));
        assert!(said.contains("pointed none") && said.contains(".teardropHoles({ flat: true })"), "{said}");
        let (_, after) = measured(&thin(r#"{"op":"teardrop_holes","child":4,"flat":true}"#), DVec3::Z);
        assert!((after.unsupported_mm2 - 2.0 * 2.25 * (SQRT_2 - 1.0) * 20.0).abs() < 1e-6, "{after:?}");
    }

    /// Printed up +x the same hole runs straight up: nothing lies on its
    /// side, and the refusal names `up`. Printed up -y the point is along -y.
    #[test]
    fn the_point_follows_the_way_the_body_prints() {
        let said = refusal(&bored(2.25, 16.0, r#"{"op":"teardrop_holes","child":4,"up":{"x":1,"y":0,"z":0}}"#));
        assert!(said.contains("no round hole to point") && said.contains(".teardropHoles({ up:"), "{said}");
        let (plain, _) = measured(&bored(2.25, 16.0, AS_DRAWN), -DVec3::Y);
        let (pointed, after) = measured(&bored(2.25, 16.0, r#"{"op":"teardrop_holes","child":4,"up":{"x":0,"y":-1,"z":0}}"#), -DVec3::Y);
        assert!((plain - pointed - 2.25 * 2.25 * (1.0 - FRAC_PI_4) * 20.0).abs() < VOLUME_NOISE_MM3, "took {}", plain - pointed);
        assert_eq!((after.unsupported_mm2, after.face_count), (0.0, 0), "{after:?}");
    }

    /// A bore standing straight up is no hole on its side.
    #[test]
    fn a_hole_standing_up_is_not_pointed() {
        let doc = r#"{"units":"mm","root":5,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":10}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cylinder","r":2,"h":20},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":5}},
            {"op":"difference","base":1,"tools":[3],"blend":0},
            {"op":"teardrop_holes","child":4}]}"#;
        let said = refusal(doc);
        assert!(said.contains("no round hole to point") && !said.contains("pointed none"), "{said}");
    }
}




