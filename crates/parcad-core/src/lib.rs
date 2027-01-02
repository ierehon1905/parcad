//! parcad core: the intent graph, and what is measured and drawn off the
//! mesh a kernel returns for it.
//!
//! ```text
//!   Doc  ──(parcad-occt)──>  B-rep  ──>  triangles  ──┬──>  STL, mass properties
//!  (intent)                                          └──>  renders, region maps
//! ```
//!
//! [`graph`] is deliberately ignorant of how shapes are computed; the one
//! kernel lives in the `parcad-occt` crate, behind a process boundary.

pub mod brief;
pub mod checks;
pub mod compat;
mod doc_validate;
pub mod close_up;
pub mod cut_bodies;
pub mod envelope;
pub mod extrude_holes;
pub mod font;
pub mod frame_ref;
pub mod graph;
pub mod group;
pub mod hole_cutter;
pub mod loft_advice;
pub mod loft_walls;
pub mod measure;
pub mod mechanism;
pub mod mesh;
pub mod nearest;
mod occlusion;
pub mod par;
pub mod open_fit;
pub mod overlay;
pub mod pins;
pub mod planar_supports;
pub mod printers;
pub mod render;
pub mod scale_bar;
pub mod seam;
pub mod section;
pub mod section_crossing;
pub mod select_body;
pub mod spine_contact;
mod selector_expr;
mod selector_validate;
pub mod selectors;
pub mod skin;
pub mod skin_crossing;
pub mod tags;
pub mod threemf;
pub mod view;

use serde::{Deserialize, Serialize};

/// Everything cheap that can be said about a part, in one structure.
///
/// This is what an agent gets back after every edit. The point is that it should
/// never have to ask a follow-up question to find out whether its change did what
/// it meant — the numbers are already here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartReport {
    pub units: String,
    /// Where the part actually is, measured from the geometry.
    pub bounds: measure::Aabb,
    /// Overall dimensions, as you would read them off a drawing.
    pub size: graph::V3,
    /// The box used to frame renders and size the mesh grid.
    ///
    /// Derived from the graph without evaluating anything, so it is cheap but
    /// only ever too big — a blend radius inflates it even when the blend is
    /// buried in the middle of the part. Never report this as a dimension.
    pub framing_bounds: measure::Aabb,
    /// Volume, area and centroid: the B-rep's own, or the mesh's where
    /// `mass_from_mesh` says so.
    pub mass: measure::MassProperties,
    /// True when `mass` is the mesh's: the B-rep's integrals misread a face
    /// this part has (docs/DEV_GOTCHAS.md, "A part's volume is the B-rep's, except
    /// on derived surfaces").
    #[serde(default)]
    pub mass_from_mesh: bool,
    pub mesh: mesh::MeshStats,
    /// The surface in the part's lowest plane, and how many patches it is in.
    /// See [`mesh::BedContact`]: the number that catches an underside nothing
    /// else measures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_on: Option<mesh::BedContact>,
    /// Names available to selectors, each once however many nodes wrote it.
    pub tags: Vec<String>,
    /// Number of nodes the root actually depends on. A gap between this and
    /// `total_nodes` means the document has dead nodes.
    pub live_nodes: usize,
    pub total_nodes: usize,
}
