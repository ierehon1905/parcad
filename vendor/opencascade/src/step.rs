//! What a STEP writer left out of its file. Added for parcad; see
//! PARCAD-CHANGES.md.

#[cxx::bridge]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("include/step.hxx");

        type TopoDS_Shape = opencascade_sys::ffi::TopoDS_Shape;
        type STEPControl_Writer = opencascade_sys::ffi::STEPControl_Writer;

        fn parcad_faces_left_out(writer: &STEPControl_Writer, shape: &TopoDS_Shape) -> Result<Vec<f64>>;
    }
}
