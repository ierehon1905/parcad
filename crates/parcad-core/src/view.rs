//! Cameras and framing.
//!
//! Framing is deliberately *identical* across every view: the fit is computed
//! from the bounding sphere, not the silhouette, so a feature at a given pixel in
//! the front view is at a comparable pixel in the top view. Renders taken at
//! different times are comparable for the same reason. Consistency here is worth
//! more than filling the frame.

use crate::graph::V3;
use crate::measure::Aabb;
use nalgebra::{Matrix4, Vector3};

/// Leave a little air around the part so nothing touches the frame edge.
const MARGIN: f64 = 1.06;

/// The standard views. Z is up, consistent with every mechanical CAD convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Looking along +Y, from the front. X right, Z up.
    Front,
    /// Looking along -Y, from behind.
    Back,
    /// Looking along +X, from the left.
    Left,
    /// Looking along -X, from the right.
    Right,
    /// Looking down, from above. X right, Y up.
    Top,
    /// Looking up, from below.
    Bottom,
    /// Front-top-right isometric. The default single view.
    Iso,
    /// From the side a person was looking at the part: the direction toward
    /// the viewer, in thousandths of a unit vector so it compares exactly.
    Toward([i32; 3]),
}

/// A camera's screen right, up and toward-the-viewer axes, for a viewer at `toward` with +Z kept up; one looking straight down or up keeps +Y up instead.
fn looking_from(toward: Vector3<f64>) -> (Vector3<f64>, Vector3<f64>, Vector3<f64>) {
    let toward = toward.normalize();
    let world_up = if toward.z.abs() > 0.999 { Vector3::new(0.0, 1.0, 0.0) } else { Vector3::new(0.0, 0.0, 1.0) };
    let right = world_up.cross(&toward).normalize();
    let up = toward.cross(&right).normalize();
    (right, up, toward)
}

impl View {
    pub const ALL: [View; 7] = [
        View::Iso,
        View::Front,
        View::Right,
        View::Top,
        View::Back,
        View::Left,
        View::Bottom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            View::Front => "front",
            View::Back => "back",
            View::Left => "left",
            View::Right => "right",
            View::Top => "top",
            View::Bottom => "bottom",
            View::Iso => "iso",
            View::Toward(_) => "as seen",
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        View::ALL.into_iter().find(|v| v.name() == s)
    }

    /// The view from `direction`, which points from the part to the viewer. `None` for no direction at all.
    pub fn toward(direction: [f64; 3]) -> Option<View> {
        let v = Vector3::from(direction);
        let length = v.norm();
        (length.is_finite() && length > 1e-9).then(|| View::Toward([v.x, v.y, v.z].map(|c| (c / length * 1000.0).round() as i32)))
    }

    /// The view from the sides named, as [`View::sides_seen`] writes them or as axes: `right, front, above`, `above`, `+z`.
    pub fn from_sides(words: &str) -> Option<View> {
        let mut toward = [0.0; 3];
        for word in words.split([',', ' ']).filter(|word| !word.is_empty()) {
            let (axis, way) = match word {
                "right" | "+x" => (0, 1.0),
                "left" | "-x" => (0, -1.0),
                "back" | "+y" => (1, 1.0),
                "front" | "-y" => (1, -1.0),
                "above" | "top" | "+z" => (2, 1.0),
                "below" | "bottom" | "-z" => (2, -1.0),
                _ => return None,
            };
            toward[axis] = way;
        }
        let view = View::toward(toward)?;
        Some(View::ALL.into_iter().find(|named| named.sides_seen() == view.sides_seen()).unwrap_or(view))
    }

    /// Which sides of the part this view sees, in words: `right, front, above` for the isometric.
    pub fn sides_seen(self) -> String {
        let (_, _, looking) = self.axes();
        let side = |along: f64, positive: &'static str, negative: &'static str| match along {
            a if a < -0.3 => Some(positive),
            a if a > 0.3 => Some(negative),
            _ => None,
        };
        [side(looking.x, "right", "left"), side(looking.y, "back", "front"), side(looking.z, "above", "below")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Rotation taking world axes to model axes.
    ///
    /// The renderer looks down world -Z with world +X to the right and +Y up, so
    /// each column below is the model-space direction of a screen axis:
    /// column 0 is screen-right, column 1 is screen-up, column 2 is toward the
    /// viewer.
    pub fn rotation(self) -> Matrix4<f64> {
        let (right, up, toward) = match self {
            View::Front => (
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
                Vector3::new(0.0, -1.0, 0.0),
            ),
            View::Back => (
                Vector3::new(-1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
                Vector3::new(0.0, 1.0, 0.0),
            ),
            // The two side views were mirrored until the axes were written
            // down: their screen basis had determinant -1, which is a
            // reflection and not a camera, so a boss at +Y was drawn on the
            // left of the `right` view. See
            // docs/DEV_GOTCHAS.md, "The `left` and `right` views were mirrored".
            View::Left => (
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
                Vector3::new(-1.0, 0.0, 0.0),
            ),
            View::Right => (
                Vector3::new(0.0, 1.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
                Vector3::new(1.0, 0.0, 0.0),
            ),
            View::Top => (
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ),
            View::Bottom => (
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(0.0, 0.0, -1.0),
            ),
            View::Iso => looking_from(Vector3::new(1.0, -1.0, 1.0)),
            View::Toward([x, y, z]) => looking_from(Vector3::new(x as f64, y as f64, z as f64)),
        };

        let mut m = Matrix4::identity();
        m.fixed_view_mut::<3, 3>(0, 0)
            .copy_from(&nalgebra::Matrix3::from_columns(&[right, up, toward]));
        m
    }

    /// Where the camera points and which way the image is oriented, in model
    /// space: (right, up, looking).
    ///
    /// Read straight off [`View::rotation`] rather than restated, so a camera
    /// and the sentence describing it cannot drift apart. `looking` is the
    /// negation of column 2, which points at the viewer.
    pub fn axes(self) -> (Vector3<f64>, Vector3<f64>, Vector3<f64>) {
        let m = self.rotation();
        (m.column(0).xyz(), m.column(1).xyz(), -m.column(2).xyz())
    }

    /// The same three axes as a sentence.
    ///
    /// **View names are absolute, not part-relative.** `front` looks along +Y
    /// and shows the XZ plane whichever way the part itself faces, so a part
    /// whose length runs along X has its side elevation drawn under the name
    /// `front` — perfectly consistent, and it cost a session two rounds of
    /// misread images (docs/PERCEPTION.md §2).
    pub fn orientation(self) -> String {
        let (right, up, looking) = self.axes();
        let (Some(l), Some(r), Some(u)) = (axis_word(looking), axis_word(right), axis_word(up))
        else {
            return format!(
                "looks along ({}), with ({}) right and ({}) up",
                components(looking),
                components(right),
                components(up)
            );
        };
        format!(
            "looks along {l} and shows the {}{} plane, with {r} right and {u} up",
            &r[1..],
            &u[1..]
        )
    }
}

/// `+y` for an axis-aligned unit vector, nothing for anything else.
fn axis_word(v: Vector3<f64>) -> Option<&'static str> {
    let names = [["+x", "-x"], ["+y", "-y"], ["+z", "-z"]];
    (0..3).find_map(|i| {
        let along = v[i];
        let others = (0..3).filter(|j| *j != i).all(|j| v[j].abs() < 1e-9);
        (others && along.abs() > 0.5).then(|| names[i][usize::from(along < 0.0)])
    })
}

fn components(v: Vector3<f64>) -> String {
    // The `+ 0.0` turns a component that rounds to -0.0 back into the zero it
    // is; without it the isometric reads "-0.000" and looks like a direction.
    let d = |c: f64| (c * 1000.0).round() / 1000.0 + 0.0;
    format!("{:.3}, {:.3}, {:.3}", d(v.x), d(v.y), d(v.z))
}

/// A model axis. The planes people actually cut on are the three of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        }
    }

    pub fn parse(s: &str) -> Option<Axis> {
        Axis::ALL.into_iter().find(|a| a.name() == s)
    }

    pub fn unit(self) -> Vector3<f64> {
        match self {
            Axis::X => Vector3::new(1.0, 0.0, 0.0),
            Axis::Y => Vector3::new(0.0, 1.0, 0.0),
            Axis::Z => Vector3::new(0.0, 0.0, 1.0),
        }
    }

    /// Index of this axis in a coordinate triple, and in a 4x4's rows.
    pub fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    /// A point's two coordinates in the plane across this axis, the other
    /// two axes in xyz order: `[x, y]` across z, `[y, z]` across x.
    pub fn across(self, p: [f64; 3]) -> [f64; 2] {
        match self {
            Axis::X => [p[1], p[2]],
            Axis::Y => [p[0], p[2]],
            Axis::Z => [p[0], p[1]],
        }
    }
}

/// Which side of a section plane keeps its material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Material at or below the plane on its axis survives.
    Below,
    /// Material at or above it survives.
    Above,
}

impl Keep {
    pub fn name(self) -> &'static str {
        match self {
            Keep::Below => "below",
            Keep::Above => "above",
        }
    }

    pub fn parse(s: &str) -> Option<Keep> {
        match s {
            "below" => Some(Keep::Below),
            "above" => Some(Keep::Above),
            _ => None,
        }
    }
}

/// A cutting plane, as asked for.
///
/// Both defaults exist because the useful section is nearly always the obvious
/// one, and a caller made to state it will state it wrongly: the half that has
/// to go is the half between the plane and the viewer, and that depends on the
/// view, not on the part. See [`Section::resolve`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    pub axis: Axis,
    /// Where the plane sits on that axis, mm. `None` cuts through the middle of
    /// the part.
    pub at_mm: Option<f64>,
    /// `None` keeps whichever side faces *away* from the viewer, which is the
    /// only choice that shows the cut rather than hiding it.
    pub keep: Option<Keep>,
}

/// A section resolved against one part and one view: nothing left to decide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub axis: Axis,
    pub at_mm: f64,
    pub keep: Keep,
}

impl Section {
    pub fn resolve(self, bounds: Aabb, view: View) -> Cut {
        let at_mm = self.at_mm.unwrap_or_else(|| {
            let c: V3 = bounds.center();
            [c.x, c.y, c.z][self.axis.index()]
        });

        let keep = self.keep.unwrap_or_else(|| {
            // Column 2 of the view rotation is the model-space direction that
            // points at the viewer, so its component along the section axis says
            // which half of the part is in the way.
            let toward = view.rotation().column(2).xyz();
            if toward.dot(&self.axis.unit()) > 0.0 {
                Keep::Below
            } else {
                Keep::Above
            }
        });

        Cut {
            axis: self.axis,
            at_mm,
            keep,
        }
    }
}

impl Cut {
    /// `+1` where the plane's own axis coordinate grows into removed material,
    /// `-1` where it grows into kept material.
    ///
    /// Every geometric use of a cut — the screen-space clip test, the
    /// viewport's clipping plane, the direction the cut face looks in — is
    /// this sign times something, so it is worth having once.
    pub fn sense(self) -> f64 {
        match self.keep {
            Keep::Below => 1.0,
            Keep::Above => -1.0,
        }
    }

    /// Signed distance to the half-space that survives: negative in kept
    /// material, positive in what the cut took away.
    pub fn removed_depth(self, p: [f64; 3]) -> f64 {
        self.sense() * (p[self.axis.index()] - self.at_mm)
    }

    /// Outward normal of the cut face — the direction the material went.
    pub fn normal(self) -> Vector3<f64> {
        self.axis.unit() * self.sense()
    }
}

/// Uniform scale that fits the part inside the world cube for *any* view.
///
/// Derived from the bounding sphere, so it cannot change with view direction —
/// which is exactly the property that makes views comparable.
pub fn fit_scale(bounds: Aabb) -> f64 {
    non_degenerate(bounds.radius() * MARGIN)
}

/// Uniform scale that just contains the bounding box.
///
/// Meshing wants this rather than [`fit_scale`]: the octree resolves a fixed
/// number of cells across the world cube, so every bit of empty space in that
/// cube is resolution thrown away. On a thin plate the bounding sphere is far
/// larger than the box, and the difference is several times the triangle budget.
pub fn mesh_scale(bounds: Aabb) -> f64 {
    let s = bounds.size();
    non_degenerate((s.x / 2.0).max(s.y / 2.0).max(s.z / 2.0) * MARGIN)
}

/// A degenerate part (a single point, an empty document) still needs a camera.
fn non_degenerate(v: f64) -> f64 {
    if v > 1e-9 {
        v
    } else {
        1.0
    }
}

/// World-to-model transform for meshing: axis-aligned, fitted tightly to the box.
pub fn mesh_transform(bounds: Aabb) -> Matrix4<f32> {
    let c: V3 = bounds.center();
    let m = Matrix4::new_translation(&Vector3::new(c.x, c.y, c.z))
        * Matrix4::new_scaling(mesh_scale(bounds));
    nalgebra::convert(m)
}

/// What a picture is taken of: the point in the middle of it, and half its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub centre: V3,
    pub half_mm: f64,
}

impl Frame {
    /// The whole part, at the one size every view of it shares.
    pub fn whole(bounds: Aabb) -> Self {
        Self { centre: bounds.center(), half_mm: fit_scale(bounds) }
    }

    /// `across_mm` of the part round `centre`.
    pub fn close_up(centre: V3, across_mm: f64) -> Self {
        Self { centre, half_mm: non_degenerate(across_mm / 2.0) }
    }

    pub fn across_mm(self) -> f64 {
        2.0 * self.half_mm
    }

    /// How many times deeper than it is wide the picture's box must be to hold all of the part from `view`: 1 for the whole part.
    pub fn depth_factor(self, bounds: Aabb, view: View) -> u32 {
        let (_, _, looking) = view.axes();
        let part = bounds.center();
        let along = Vector3::new(part.x - self.centre.x, part.y - self.centre.y, part.z - self.centre.z).dot(&looking).abs();
        ((along + fit_scale(bounds)) / self.half_mm - 1e-6).ceil().max(1.0) as u32
    }
}

/// World-to-model transform for a given view: fit the frame, then orient it.
pub fn view_transform(frame: Frame, view: View) -> Matrix4<f32> {
    nalgebra::convert(fit_transform_f64(frame, view.rotation()))
}

fn fit_transform_f64(frame: Frame, rotation: Matrix4<f64>) -> Matrix4<f64> {
    let c = frame.centre;
    let translate = Matrix4::new_translation(&Vector3::new(c.x, c.y, c.z));
    let scale = Matrix4::new_scaling(frame.half_mm);

    // Read right to left: rotate the world cube into the view orientation, blow
    // it up to the size of the part, then move it onto the part.
    translate * scale * rotation
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence is derived from the camera rather than written beside it, so
    /// a view that is re-aimed cannot keep describing where it used to point.
    /// What a reply calls a side is what a caller may ask for.
    #[test]
    fn a_side_reads_back_as_it_is_written() {
        for view in View::ALL {
            assert_eq!(View::from_sides(&view.sides_seen()), Some(view));
        }
        assert_eq!(View::from_sides("+z"), Some(View::Top));
        assert_eq!(View::from_sides("above"), Some(View::Top));
        assert_eq!(View::from_sides("left, below").map(View::sides_seen), Some("left, below".to_string()));
        assert_eq!([View::from_sides("isometric"), View::from_sides("")], [None, None]);
    }

    #[test]
    fn every_view_says_which_way_it_looks() {
        for view in View::ALL {
            let (right, up, looking) = view.axes();
            assert!((looking + view.rotation().column(2).xyz()).norm() < 1e-12);
            // A camera is a rotation, so its three screen axes are right-handed
            // in model space. A determinant of −1 is a mirror, and a mirrored
            // view is a picture of a part that was never modelled.
            assert!(
                (view.rotation().determinant() - 1.0).abs() < 1e-12,
                "the {} view reflects rather than rotates (det {})",
                view.name(),
                view.rotation().determinant()
            );
            assert!(
                right.cross(&up).dot(&looking) < 0.0,
                "{} is mirrored",
                view.name()
            );
        }

        assert_eq!(
            View::Front.orientation(),
            "looks along +y and shows the xz plane, with +x right and +z up"
        );
        // Standing at +X looking back at the part, +Y is on your right. It was
        // reported, and drawn, as -y.
        assert_eq!(
            View::Right.orientation(),
            "looks along -x and shows the yz plane, with +y right and +z up"
        );
        assert_eq!(
            View::Top.orientation(),
            "looks along -z and shows the xy plane, with +x right and +y up"
        );
        // The isometric has no model axis to name, so it gives the numbers.
        assert_eq!(
            View::Iso.orientation(),
            "looks along (-0.577, 0.577, -0.577), with (0.707, 0.707, 0.000) right \
             and (-0.408, 0.408, 0.816) up"
        );
    }
}
