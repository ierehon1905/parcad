//! Lowering the intent graph onto OCCT.
//!
//! The [`Doc`](parcad_core::graph::Doc) says what a part is; this file says how
//! OCCT builds it. A `blend` on a union is "do the boolean, then fillet the
//! edges the boolean created" — mechanism, not intent, which is the whole
//! reason the graph does not mention it.
//!
//! This code runs only inside the worker process. It is allowed to die.

use anyhow::{bail, Result};
use opencascade::primitives::{BlendContinuity, JoinContinuity, Treatment, Unification};
use parcad_core::selectors::Dihedral;
use std::collections::HashMap;
use glam::{DMat3, DVec3};
use opencascade::{
    adhoc::AdHocShape,
    angle::Angle,
    primitives::{BooleanShape, Edge, Face, Identity, OffsetJoin, PointState, SecondLeg, Shape, Solid, Wire},
    curve::LoftProfile,
    sweep::{Helix as SweptHelix, HelixByTurn, SweepFrame},
};
use parcad_core::{
    compat,
    graph::{
        loft_extent, ChamferCorner, ChamferFace, ChamferLegs, Doc, EdgeTarget, FilletContinuity, FilletCorner, FilletRecipe, Hand, NodeId, Op, ShellCorners,
        js_string, tightest_bend, SpinePiece, SweepSection, SweepSpine, ThreadEnd, ThreadForm, V3,
    },
    section::{Section, Segment},
    spine_contact::{spine_approach, Approach},
    selectors::{
        AxisDirection, AxisExtreme, CurveKind, DirectionRef, EdgeExpectation, EdgeRole,
        EdgeSelector, EntityKind, Extreme, FaceSelector, FaceTarget, Predicate, ReduceOp,
        SelectorExpr, SurfaceKind, Traversal, VertexSelector,
    },
};

use crate::protocol::{breadcrumb, edge_curve, note, Collision, EdgeCurve, TargetVertex, TreatmentEdges};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;


#[path = "../surfaces.rs"]
pub(crate) mod surfaces;
pub use kind::{kind_of, Kind};

mod ahead;
mod anchors;
mod assembly;
mod boolean;
mod cache;
mod cut_check;
mod dfm;
mod fit;
mod frames;
mod kind;
mod lineage;
mod measure;
mod ops;
mod scrape;
mod section;
mod selector_eval;
mod selectors;
mod thread;
mod topology;
mod treatment;
mod validity;

#[cfg(test)]
mod tests;

pub(crate) use ahead::build_ahead;
pub use anchors::{anchors_to_measure, resolve_motion_specs};
pub use assembly::{build_part, build_with_treatment_edges, BuiltBody, BuiltPart, NamedFaces};
pub use cache::{with_reuse, BuildCache};
pub use fit::{build, check_fit, clear_by_at_least, fit_apart, fit_between, fit_seated, Outline};
pub use measure::{measuring_fits, Measured};
pub use section::section_face_verdict;
pub use selectors::{inspect_edge_target, TargetGeometry};
pub use topology::{logical_edges, LogicalEdge};
pub use validity::{check_finished, node_that_broke, shares_an_edge};

pub(crate) use fit::box_gap;
pub(crate) use selectors::{hole_rims, HoleRim};
pub(crate) use topology::{
    edges_shown_and_split_of, joined_end_to_end, selectable_edges,
    AdjacentFaceInfo, EdgeCurveKind, SelectableEdge,
};

#[allow(unused_imports)]
use anchors::*;
#[allow(unused_imports)]
use assembly::*;
#[allow(unused_imports)]
use boolean::*;
#[allow(unused_imports)]
use cache::*;
use cut_check::*;
#[allow(unused_imports)]
use fit::*;
#[allow(unused_imports)]
use frames::*;
#[allow(unused_imports)]
use lineage::*;
#[allow(unused_imports)]
use measure::*;
#[allow(unused_imports)]
use ops::*;
use scrape::*;
#[allow(unused_imports)]
use section::*;
#[allow(unused_imports)]
use selector_eval::*;
#[allow(unused_imports)]
use selectors::*;
#[allow(unused_imports)]
use thread::*;
#[allow(unused_imports)]
use topology::*;
#[allow(unused_imports)]
use treatment::*;
#[allow(unused_imports)]
use validity::*;
