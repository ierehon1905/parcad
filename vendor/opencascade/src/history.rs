//! Thin access to OCCT's operation history.
//!
//! `TopoDS` array positions are transient, but an OCCT builder can tell us how
//! a concrete input sub-shape evolved through the operation that just ran.
//! Keeping this bridge here lets the high-level wrapper expose that fact without
//! leaking C++ handles to parcad itself.

#[cxx::bridge]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("include/history.hxx");

        type TopoDS_Shape = opencascade_sys::ffi::TopoDS_Shape;
        type TopoDS_Edge = opencascade_sys::ffi::TopoDS_Edge;
        type TopoDS_Face = opencascade_sys::ffi::TopoDS_Face;
        type ParcadBoolean;
        type ParcadEdgeTreatment;
        type ParcadUnify;

        fn parcad_cut_with_history(
            base: &TopoDS_Shape,
            tool: &TopoDS_Shape,
        ) -> UniquePtr<ParcadBoolean>;
        fn parcad_fuse_with_history(
            base: &TopoDS_Shape,
            tool: &TopoDS_Shape,
        ) -> UniquePtr<ParcadBoolean>;
        fn parcad_boolean_with_history(base: &TopoDS_Shape, is_cut: bool) -> UniquePtr<ParcadBoolean>;
        fn parcad_common(base: &TopoDS_Shape, tool: &TopoDS_Shape) -> UniquePtr<TopoDS_Shape>;
        fn parcad_section(one: &TopoDS_Shape, other: &TopoDS_Shape) -> UniquePtr<TopoDS_Shape>;
        fn parcad_common_with_history(base: &TopoDS_Shape) -> UniquePtr<ParcadBoolean>;
        fn add_tool(self: Pin<&mut ParcadBoolean>, tool: &TopoDS_Shape);
        fn build(self: Pin<&mut ParcadBoolean>);

        fn result(self: &ParcadBoolean) -> &TopoDS_Shape;
        fn section_edges(self: &ParcadBoolean) -> UniquePtr<CxxVector<TopoDS_Shape>>;
        fn modified(
            self: &ParcadBoolean,
            original: &TopoDS_Shape,
        ) -> UniquePtr<CxxVector<TopoDS_Shape>>;
        fn is_deleted(self: &ParcadBoolean, original: &TopoDS_Shape) -> bool;
        fn alerts(self: &ParcadBoolean) -> String;

        fn parcad_fillet_with_history(
            base: &TopoDS_Shape,
            reach: f64,
        ) -> UniquePtr<ParcadEdgeTreatment>;
        fn parcad_chamfer_with_history(base: &TopoDS_Shape) -> UniquePtr<ParcadEdgeTreatment>;
        fn add(self: Pin<&mut ParcadEdgeTreatment>, distance: f64, edge: &TopoDS_Edge);
        fn add_unequal(
            self: Pin<&mut ParcadEdgeTreatment>,
            distance: f64,
            second: f64,
            by_angle: bool,
            edge: &TopoDS_Edge,
            face: &TopoDS_Face,
        );
        fn build(self: Pin<&mut ParcadEdgeTreatment>) -> bool;
        fn failure(self: &ParcadEdgeTreatment) -> String;
        fn join_continuity(
            self: Pin<&mut ParcadEdgeTreatment>,
            angle_deg: &mut f64,
            curvature_jump_per_mm: &mut f64,
        ) -> usize;
        fn widest_edge_gap(self: Pin<&mut ParcadEdgeTreatment>) -> f64;
        fn result(self: Pin<&mut ParcadEdgeTreatment>) -> &TopoDS_Shape;
        fn input(self: &ParcadEdgeTreatment) -> &TopoDS_Shape;
        fn generated(
            self: Pin<&mut ParcadEdgeTreatment>,
            original: &TopoDS_Edge,
        ) -> UniquePtr<CxxVector<TopoDS_Shape>>;
        fn modified(
            self: Pin<&mut ParcadEdgeTreatment>,
            original: &TopoDS_Shape,
        ) -> UniquePtr<CxxVector<TopoDS_Shape>>;
        fn is_deleted(self: Pin<&mut ParcadEdgeTreatment>, original: &TopoDS_Shape) -> bool;

        fn parcad_unify_with_history(shape: &TopoDS_Shape) -> UniquePtr<ParcadUnify>;
        fn settled(self: Pin<&mut ParcadUnify>, input: &TopoDS_Shape);
        fn build(self: Pin<&mut ParcadUnify>);
        fn result(self: &ParcadUnify) -> &TopoDS_Shape;
        fn modified(
            self: &ParcadUnify,
            original: &TopoDS_Shape,
        ) -> UniquePtr<CxxVector<TopoDS_Shape>>;
        fn is_deleted(self: &ParcadUnify, original: &TopoDS_Shape) -> bool;
    }
}
