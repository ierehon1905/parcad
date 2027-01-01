//! What a cut and an intersection are held to. OpenCASCADE raises no error for either one made
//! wrong, and its own check passes the result; see docs/GOTCHAS.md, "A cut that took too much, or
//! too little".

use super::*;
use opencascade::primitives::{Compound, PointState};

/// Points a side each face of a result is sampled at to find what should not be there.
const LEFT_GRID: usize = 3;

fn inside(solid: &Shape, points: Vec<DVec3>) -> Vec<DVec3> {
    let states = solid.classify_points(&points, KEPT_TOLERANCE_MM);
    points.into_iter().zip(states).filter(|(_, state)| *state == PointState::Inside).map(|(p, _)| p).collect()
}

/// Those of `points` that `solid` does not hold; one outside its box is not asked about.
fn outside(solid: &Reach, points: Vec<DVec3>) -> Vec<DVec3> {
    let near = |p: &DVec3| solid.enclosing.is_none_or(|(lo, hi)| p.cmpge(lo).all() && p.cmple(hi).all());
    let asked: Vec<DVec3> = points.iter().copied().filter(near).collect();
    let mut answers = solid.shape.classify_points(&asked, KEPT_TOLERANCE_MM).into_iter();
    points.into_iter().filter(|p| !near(p) || answers.next() == Some(PointState::Outside)).collect()
}

/// The faces of a shape alone: a point inside a solid is 0 mm from it.
struct Boundary(std::cell::OnceCell<Shape>);

impl Boundary {
    fn new() -> Self {
        Self(std::cell::OnceCell::new())
    }

    /// Whether `p` is further from the faces of `shape` than the tolerance, measured.
    fn is_off(&self, shape: &Shape, p: DVec3) -> bool {
        let faces = self.0.get_or_init(|| Compound::from_shapes(shape.faces().map(Shape::from)).into());
        faces.distance_to_point(p).is_none_or(|(gap, _)| gap > KEPT_TOLERANCE_MM)
    }
}

/// The first of `points` that is not on the faces of `shape`, measured.
fn first_off(shape: &Shape, points: Vec<DVec3>) -> Option<DVec3> {
    let boundary = Boundary::new();
    points.into_iter().find(|p| boundary.is_off(shape, *p))
}

/// The place in `points` of the first that is not on a face of `result`, though all should be.
fn first_missing(result: &Shape, points: &[DVec3]) -> Option<usize> {
    let states = result.classify_points(points, KEPT_TOLERANCE_MM);
    let boundary = Boundary::new();
    (0..points.len()).find(|&i| states[i] != PointState::OnBoundary && boundary.is_off(result, points[i]))
}

fn made_wrong(which: &str, what: &str, at: DVec3) -> anyhow::Error {
    anyhow::anyhow!(
        "{which}, and the kernel made it wrong without an error: {what}, at \
         [{:.3}, {:.3}, {:.3}]. That happens where a face of one runs along a seam, a rim or a \
         tangent line of the other, or touches it without crossing it. Move one of them by \
         0.01 mm, or turn it by a degree, so that they cross; take a tool that ends flush with a \
         face of the part past that face",
        at.x,
        at.y,
        at.z
    )
}

/// Refuse a cut that left material inside a tool, took some that no tool
/// reaches, or left no wall where a tool went in.
pub(in crate::backend) fn require_cut_made(
    which: &str,
    cutters: &[CombinedTool],
    material: &Shape,
    result: &Shape,
) -> Result<()> {
    let boxes: Option<Vec<(DVec3, DVec3)>> = cutters.iter().map(|tool| tool.reach.enclosing).collect();
    let Some(boxes) = boxes else {
        return Ok(());
    };
    for (tool, points) in cutters.iter().zip(result.face_points_in(&boxes, LEFT_GRID)) {
        if let Some(p) = first_off(&tool.shape, inside(&tool.shape, points)) {
            return Err(made_wrong(which, "material was left inside the tool", p));
        }
    }

    let kept = result.hold_faces();
    let clear_of_tools = |mut points: Vec<DVec3>, but: Option<usize>| {
        for (_, tool) in cutters.iter().enumerate().filter(|(i, _)| Some(*i) != but) {
            points = outside(&tool.reach, points);
        }
        points
    };
    let mut due = clear_of_tools(kept.grid_off(material, KEPT_GRID), None);
    let untouched = due.len();
    let mut walls: Vec<DVec3> = Vec::new();
    for (i, tool) in cutters.iter().enumerate() {
        walls.extend(clear_of_tools(kept.grid_off(&tool.shape, KEPT_GRID), Some(i)));
    }
    due.extend(inside(material, walls));
    match first_missing(result, &due) {
        Some(i) if i < untouched => Err(made_wrong(which, "the part lost material that no tool reaches", due[i])),
        Some(i) => Err(made_wrong(which, "the tool left no wall where it entered the part", due[i])),
        None => Ok(()),
    }
}

/// Refuse an intersection that goes outside `one` or `other`, or lacks a part they share.
pub(in crate::backend) fn require_common_made(which: &str, one: &Shape, other: &Shape, result: &Shape) -> Result<()> {
    let whole = result.bounds_enclosing();
    let faces = whole.map(|whole| result.face_points_in(&[whole], LEFT_GRID).concat()).unwrap_or_default();
    for solid in [one, other] {
        if let Some(p) = first_off(solid, outside(&Reach::of(solid), faces.clone())) {
            return Err(made_wrong(which, "the result goes outside one of the two", p));
        }
    }
    let kept = result.hold_faces();
    let mut shared = inside(other, kept.grid_off(one, KEPT_GRID));
    shared.extend(inside(one, kept.grid_off(other, KEPT_GRID)));
    match first_missing(result, &shared) {
        Some(i) => Err(made_wrong(which, "a part that the two share is missing", shared[i])),
        None => Ok(()),
    }
}
