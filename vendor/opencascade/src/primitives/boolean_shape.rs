use crate::{
    history::ffi,
    primitives::{Edge, Face, Shape},
};
use cxx::UniquePtr;
use opencascade_sys::ffi as sys;
use std::ops::{Deref, DerefMut};

/// The result of running a boolean operation (union, subtraction, intersection)
/// on two shapes.
pub struct BooleanShape {
    pub shape: Shape,
    pub new_edges: Vec<Edge>,
    /// The base and every tool, for [`Shape::into_unified`].
    pub inputs: Vec<Shape>,
    history: UniquePtr<ffi::ParcadBoolean>,
}

impl Deref for BooleanShape {
    type Target = Shape;

    fn deref(&self) -> &Self::Target {
        &self.shape
    }
}

impl DerefMut for BooleanShape {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.shape
    }
}

impl BooleanShape {
    pub(crate) fn cut(base: &Shape, tool: &Shape) -> Self {
        Self::cut_inner(&base.inner, &tool.inner)
    }

    pub(crate) fn fuse(base: &Shape, tool: &Shape) -> Self {
        Self::fuse_inner(&base.inner, &tool.inner)
    }

    pub(crate) fn cut_inner(base: &sys::TopoDS_Shape, tool: &sys::TopoDS_Shape) -> Self {
        Self::from_history(ffi::parcad_cut_with_history(base, tool), vec![owned(base), owned(tool)])
    }

    pub(crate) fn fuse_inner(base: &sys::TopoDS_Shape, tool: &sys::TopoDS_Shape) -> Self {
        Self::from_history(ffi::parcad_fuse_with_history(base, tool), vec![owned(base), owned(tool)])
    }

    /// `base` minus every one of `tools`, as one boolean: the result does not
    /// depend on the order the tools are listed in. Added for parcad; see
    /// PARCAD-CHANGES.md.
    pub fn cut_all<'a>(base: &Shape, tools: impl IntoIterator<Item = &'a Shape>) -> Self {
        Self::many(base, tools, true)
    }

    /// `base` fused with every one of `tools`, as one boolean.
    pub fn fuse_all<'a>(base: &Shape, tools: impl IntoIterator<Item = &'a Shape>) -> Self {
        Self::many(base, tools, false)
    }

    /// What `base` and `tool` have in common, with what every face and edge
    /// of both became. Added for parcad; see PARCAD-CHANGES.md.
    pub fn common(base: &Shape, tool: &Shape) -> Self {
        Self::built(base, ffi::parcad_common_with_history(&base.inner), [tool])
    }

    /// What `base` has in common with any of `tools`, as one boolean: each is an
    /// argument of its own, so tools that touch are split where they do.
    pub fn common_all<'a>(base: &Shape, tools: impl IntoIterator<Item = &'a Shape>) -> Self {
        Self::built(base, ffi::parcad_common_with_history(&base.inner), tools)
    }

    /// The edges along which the faces of `one` and `other` cross; none where
    /// the kernel did not finish, since asking it for the shape then throws.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn section(one: &Shape, other: &Shape) -> Option<Shape> {
        let mut section = sys::BRepAlgoAPI_Section_ctor(&one.inner, &other.inner);
        section.IsDone().then(|| Shape { inner: sys::TopoDS_Shape_to_owned(section.pin_mut().Shape()) })
    }

    fn many<'a>(base: &Shape, tools: impl IntoIterator<Item = &'a Shape>, is_cut: bool) -> Self {
        Self::built(base, ffi::parcad_boolean_with_history(&base.inner, is_cut), tools)
    }

    fn built<'a>(
        base: &Shape,
        mut history: UniquePtr<ffi::ParcadBoolean>,
        tools: impl IntoIterator<Item = &'a Shape>,
    ) -> Self {
        let mut inputs = vec![base.clone()];
        for tool in tools {
            history.pin_mut().add_tool(&tool.inner);
            inputs.push(tool.clone());
        }
        history.pin_mut().build();
        Self::from_history(history, inputs)
    }

    fn from_history(history: UniquePtr<ffi::ParcadBoolean>, inputs: Vec<Shape>) -> Self {
        let shape = owned(history.result());
        let new_edges = edges(history.section_edges());

        Self {
            shape,
            new_edges,
            inputs,
            history,
        }
    }

    pub fn new_edges(&self) -> impl Iterator<Item = &Edge> {
        self.new_edges.iter()
    }

    /// Result edges that replace `edge` in this Boolean operation.
    pub fn modified(&self, edge: &Edge) -> Vec<Edge> {
        edges(self.history.modified(sys::cast_edge_to_shape(&edge.inner)))
    }

    /// Whether `edge` was entirely removed by this Boolean operation.
    pub fn is_deleted(&self, edge: &Edge) -> bool {
        self.history
            .is_deleted(sys::cast_edge_to_shape(&edge.inner))
    }

    /// Result faces that replace `face` in this Boolean operation. Added for
    /// parcad, the same relation as `modified` one topology type up; see
    /// PARCAD-CHANGES.md.
    pub fn modified_face(&self, face: &Face) -> Vec<Face> {
        faces(self.history.modified(sys::cast_face_to_shape(&face.inner)))
    }

    /// Whether `face` was entirely removed by this Boolean operation.
    pub fn is_deleted_face(&self, face: &Face) -> bool {
        self.history
            .is_deleted(sys::cast_face_to_shape(&face.inner))
    }

    /// Every error and warning the kernel raised while building this result,
    /// by alert name; empty when it raised none. Added for parcad; see
    /// PARCAD-CHANGES.md.
    pub fn alerts(&self) -> String {
        self.history.alerts()
    }

    pub fn fillet_new_edges(&mut self, radius: f64) {
        self.shape.fillet_edges(radius, &self.new_edges);
    }

    pub fn chamfer_new_edges(&mut self, distance: f64) {
        self.shape.chamfer_edges(distance, &self.new_edges);
    }
}

fn owned(shape: &sys::TopoDS_Shape) -> Shape {
    Shape { inner: sys::TopoDS_Shape_to_owned(shape) }
}

pub(crate) fn faces(shapes: UniquePtr<cxx::CxxVector<sys::TopoDS_Shape>>) -> Vec<Face> {
    shapes
        .iter()
        .map(|shape| Face {
            inner: sys::TopoDS_Face_to_owned(sys::TopoDS_cast_to_face(shape)),
        })
        .collect()
}

pub(crate) fn edges(shapes: UniquePtr<cxx::CxxVector<sys::TopoDS_Shape>>) -> Vec<Edge> {
    shapes
        .iter()
        .map(|shape| Edge {
            inner: sys::TopoDS_Edge_to_owned(sys::TopoDS_cast_to_edge(shape)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::adhoc::AdHocShape;
    use glam::DVec3;

    #[test]
    fn cut_reports_new_and_modified_edges() {
        let base = AdHocShape::make_box_point_point(
            DVec3::new(-10.0, -10.0, -10.0),
            DVec3::new(10.0, 10.0, 10.0),
        )
        .0;
        let tool = AdHocShape::make_box_point_point(
            DVec3::new(0.0, -12.0, -12.0),
            DVec3::new(12.0, 12.0, 12.0),
        )
        .0;

        let cut = base.subtract(&tool);

        assert!(!cut.new_edges.is_empty());
        assert!(base.edges().any(|edge| !cut.modified(&edge).is_empty()));
        assert!(base.edges().any(|edge| !cut.is_deleted(&edge)));
    }
}
