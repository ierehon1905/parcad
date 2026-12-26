//! Faces a turn carries onto themselves: whole bands about its axis, which
//! stand where they stood at every pose, so a distance to one measured once
//! holds for the whole turn.

use glam::DVec3;
use opencascade::inspect::{CurveInfo, CurveType, SurfaceType};
use opencascade::primitives::Face;

/// How far off the axis a centre may lie, mm: the kernel's own tolerance.
const OFF_AXIS_MM: f64 = 1e-7;
/// The sine of the angle an axis may make with the turn's.
const OFF_PARALLEL: f64 = 1e-10;

/// The line a body turns about.
#[derive(Clone, Copy)]
pub(super) struct Axis {
    pub at: DVec3,
    /// Of unit length.
    pub along: DVec3,
}

impl Axis {
    fn holds(&self, centre: DVec3) -> bool {
        (centre - self.at).cross(self.along).length() <= OFF_AXIS_MM
    }

    fn is_along(&self, direction: DVec3) -> bool {
        direction.normalize_or_zero().cross(self.along).length() <= OFF_PARALLEL && direction != DVec3::ZERO
    }

    /// Whether the turn carries `face` onto itself: its surface is one of
    /// revolution about the axis, and nothing but circles about the axis
    /// bounds it. An edge the face lies on both sides of, a cylinder's seam,
    /// bounds nothing.
    pub fn turns_onto_itself(&self, face: &Face) -> bool {
        let Some(surface) = face.surface_info() else {
            return false;
        };
        let revolved = match surface.kind {
            SurfaceType::Plane => surface.normal.is_some_and(|normal| self.is_along(normal)),
            SurfaceType::Cylinder | SurfaceType::Cone | SurfaceType::Torus => {
                surface.axis.is_some_and(|axis| self.is_along(axis)) && surface.origin.is_some_and(|origin| self.holds(origin))
            }
            SurfaceType::Sphere => surface.origin.is_some_and(|origin| self.holds(origin)),
            SurfaceType::BSpline | SurfaceType::Other => false,
        };
        if !revolved {
            return false;
        }
        let mut unpaired: Vec<CurveInfo> = Vec::new();
        // An edge with no curve is a point: a cone's tip, a sphere's pole.
        for edge in face.edges().filter_map(|edge| edge.curve_info()) {
            if self.is_circled_by(&edge) {
                continue;
            }
            match unpaired.iter().position(|other| same_edge(other, &edge)) {
                Some(other) => {
                    unpaired.swap_remove(other);
                }
                None => unpaired.push(edge),
            }
        }
        unpaired.is_empty()
    }

    fn is_circled_by(&self, edge: &CurveInfo) -> bool {
        edge.kind == CurveType::Circle && edge.circle.is_some_and(|circle| self.is_along(circle.axis) && self.holds(circle.center))
    }
}

/// Whether two of a face's edges are one, come to from either side.
fn same_edge(a: &CurveInfo, b: &CurveInfo) -> bool {
    let near = |p: DVec3, q: DVec3| (p - q).length() <= OFF_AXIS_MM;
    let ends = (near(a.start, b.start) && near(a.end, b.end)) || (near(a.start, b.end) && near(a.end, b.start));
    ends && near(a.midpoint, b.midpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencascade::adhoc::AdHocShape;
    use opencascade::primitives::Shape;

    /// How many of a shape's faces a turn about z carries onto themselves, of
    /// how many.
    fn still(shape: &Shape) -> (usize, usize) {
        let about_z = Axis { at: DVec3::ZERO, along: DVec3::Z };
        (shape.faces().filter(|face| about_z.turns_onto_itself(face)).count(), shape.faces().count())
    }

    fn cylinder(at: DVec3, radius: f64) -> Shape {
        AdHocShape::make_cylinder(at, radius, 10.0).0
    }

    fn without_box(shape: &Shape, lo: [f64; 3], hi: [f64; 3]) -> Shape {
        shape.subtract(&AdHocShape::make_box_point_point(DVec3::from_array(lo), DVec3::from_array(hi))).into()
    }

    #[test]
    fn a_whole_band_about_the_axis_turns_onto_itself() {
        assert_eq!(still(&cylinder(DVec3::ZERO, 8.0)), (3, 3));
        let ring: Shape = cylinder(DVec3::ZERO, 8.0).subtract(&cylinder(DVec3::ZERO, 5.0)).into();
        assert_eq!(still(&ring), (4, 4));
    }

    #[test]
    fn a_band_the_turn_would_show_moving_does_not() {
        assert_eq!(still(&cylinder(DVec3::new(0.01, 0.0, 0.0), 8.0)), (0, 3), "a hundredth off the axis");
        // Cut in half: no band goes all the way round.
        let half = without_box(&cylinder(DVec3::ZERO, 8.0), [-9.0, 0.0, -1.0], [9.0, 9.0, 11.0]);
        assert_eq!(still(&half).0, 0);
        // A slot in the rim leaves the bottom whole and nothing else.
        let slotted = without_box(&cylinder(DVec3::ZERO, 8.0), [6.0, -1.0, 4.0], [9.0, 1.0, 11.0]);
        assert_eq!(still(&slotted), (1, 7));
    }
}
