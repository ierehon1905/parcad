//! B-rep backend for parcad, built on OpenCASCADE.
//!
//! Two halves that never share a process:
//!
//! - [`backend`] lowers an intent graph onto OCCT. It runs in the worker, and it
//!   is allowed to die.
//! - [`host`] runs that worker behind a pipe and a deadline, and turns every
//!   outcome — including the ones OCCT expresses by terminating the process —
//!   into a value the caller can act on.
//!
//! The split exists because OCCT's `Standard_Failure` does not derive from
//! `std::exception`, escapes the `cxx` bridge's catch, and calls
//! `std::terminate`. No amount of Rust error handling survives that in-process.

//! Only the worker needs OpenCASCADE, so [`backend`] sits behind the `kernel`
//! feature. A caller that just wants to *ask* for geometry — the desktop app,
//! the CLI — depends on this crate with default features and never compiles a
//! line of C++.

#[cfg(feature = "kernel")]
pub mod backend;
pub mod backstop;
pub mod bodies;
#[cfg(feature = "kernel")]
pub mod finish;
pub mod drawing;
pub mod host;
pub mod mirror;
#[cfg(feature = "kernel")]
pub mod motion;
#[cfg(feature = "kernel")]
pub mod openings;
pub mod packet;
#[cfg(feature = "kernel")]
pub mod perceive;
#[cfg(feature = "kernel")]
pub mod press_fit;
pub mod protocol;
#[cfg(feature = "kernel")]
pub mod resident;
#[cfg(feature = "kernel")]
pub mod seam;
#[cfg(feature = "kernel")]
pub mod serve;
#[cfg(feature = "kernel")]
pub mod overhang;
#[cfg(feature = "kernel")]
mod dropped_in;
#[cfg(feature = "kernel")]
mod room;
#[cfg(feature = "kernel")]
mod skinned;
#[cfg(feature = "kernel")]
mod stepped;
#[cfg(feature = "kernel")]
mod teardrop;
#[cfg(feature = "kernel")]
mod threads;

/// What the refusal of a STEP file that would lack a face says, for a caller
/// that can do without the file.
pub const STEP_LEFT_FACES_OUT: &str = "so no file was written";

pub use bodies::{body_meshes, measure_bodies, measure_body_stats, BodyMeshStats, MeasuredBody};
pub use host::{
    check_fit, confine_workers, default_timeout, default_worker_memory, evaluate, fit_pairs, inspect_edge_target, on_a_worker_aside, perceive,
    probe_step, run, with_kernel, worker_file, Kernel, OcctError, OnDrawn, Options, WorkerFile, WorkerLimits,
};
pub use protocol::{
    AnchorMeasured, BodyFit, BodyKind, BodySpan, SurfaceMeasure, CurveProbe, EdgeCurve, ExactMass, Exactly, FaceProbe, FitReport, HoleMeasure, MeshFor, Pairs, PairsFitted, Perceive, Perceived,
    PointResult, PressFit, RayHitResult, RayLine, RayResult, SolidProbe, StepProbe, StepTitle, Success, SurfaceProbe,
    TagBounds, TargetPreview, TargetVertex, ThicknessResult, ThicknessSample, ThicknessSpec, ThinKind,
    Timings, Topology, WireProbe,
};
