//! How thick the material is: what the sweep is asked and what it answers.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessSpec {
    /// Cap on the surface points the sweep measures from: the tessellation's
    /// nodes and a lattice over every triangle, at the finest spacing that
    /// fits, one per cell of that spacing on each face.
    pub max_samples: usize,
    /// Samples at or below this are counted and listed individually.
    #[serde(default)]
    pub threshold_mm: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessResult {
    /// Surface points that produced a measurement.
    pub samples: usize,
    /// Surface points that did not: one the exact surface could not be
    /// projected back onto, or where no ball could be sized.
    pub discarded: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// The thinnest place no [`Beside`] bears on, where there is one.
    pub min: Option<ThicknessSample>,
    /// Samples at or below the threshold that are not [`ThinKind::Edge`].
    pub below_threshold: usize,
    /// Samples at or below the threshold that only read thin because they sit
    /// beside a sharp edge.
    #[serde(default)]
    pub below_threshold_at_edges: usize,
    /// Places, worst first: every sample below the threshold grouped with its
    /// neighbours of the same kind, feathers and walls before edges, and those
    /// another body printed with this one bears on ([`Beside`]) after the rest,
    /// so that none of them takes a place from a wall that is really thin.
    /// Without a threshold, the worst samples spread across the part.
    pub thin_spots: Vec<ThicknessSample>,
    /// The sweep's sample spacing, mm: every point of every face is within
    /// this of a sample on the same face, to the mesher's deflection.
    #[serde(default)]
    pub spacing_mm: f64,
    /// Edges whose angle was read along their whole length, and pairs of
    /// faces not sharing an edge whose least distance was computed exactly.
    #[serde(default)]
    pub edges_checked: usize,
    #[serde(default)]
    pub face_pairs_checked: usize,
    /// Surface bodies left out: a surface has no material to be thick.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces_skipped: Vec<String>,
}

/// What a thin reading is, from the two faces it lies between. Ordered by how
/// much it matters to a part that has to be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThinKind {
    /// Two faces that meet at a shallow angle: material tapering to nothing
    /// over a band as wide as the threshold divided by the angle's tangent.
    /// The shape of a cut that grazed another feature. The edge itself is
    /// reported at zero, from the angle read along it.
    Feather,
    /// Two faces nearly parallel where the ball touches them, or two that do
    /// not meet: a wall, a floor, a web between holes.
    #[default]
    Wall,
    /// A ball wedged into a corner of 60° or more. Every sharp edge reads thin
    /// right beside itself, and a round reads its own diameter.
    Edge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessSample {
    /// The diameter of the largest ball inside the material that touches the
    /// surface at `at`, mm.
    pub thickness_mm: f64,
    pub at: [f64; 3],
    /// Where that ball touches the boundary again.
    pub opposite: [f64; 3],
    /// Unit vector into the material at `at`, the surface's own normal; the
    /// ball's centre is half the thickness along it.
    pub inward: [f64; 3],
    /// Tags of the face `at` is on, then of the face `opposite` is on.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub opposite_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default)]
    pub kind: ThinKind,
    /// The angle the two surfaces enclose where the ball touches them, in
    /// degrees: 180 less the angle between the two contacts seen from its centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    /// What each face is where it has no tag to name it, e.g. `cylinder r 1.5
    /// along z near (-46, 26, 14)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opposite_surface: Option<String>,
    /// The two faces' traversal indices in their body; worker-side only.
    #[serde(skip)]
    pub faces: (usize, usize),
    /// For a place: how many samples it groups, and the size of the box they
    /// span. 1 and absent for a single sample.
    #[serde(default = "one")]
    pub samples: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent_mm: Option<[f64; 3]>,
    /// The box a reading already covers before grouping — a feather's run
    /// along its edge; worker-side only.
    #[serde(skip)]
    pub span: Option<([f64; 3], [f64; 3])>,
    /// A feather's seam as it was read along the edge where it is sharp: each
    /// point, and the way into the material there; worker-side only.
    #[serde(skip)]
    pub seam: Vec<([f64; 3], [f64; 3])>,
    /// A feather whose two faces one node drew, along a straight edge: a
    /// sharp corner of an outline rather than a cut that grazed a feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<DrawnCorner>,
    /// Where the reading is a screw thread's own shape, what of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadReading>,
    /// For a body printed together with others: the one of them that has room
    /// for a line beside this place, with no air between, so that the printed
    /// object is not thin here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<Beside>,
}

/// Material of the same printed object against a thin place's side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    /// A body printed together with the thin one.
    pub body: String,
    /// A ball inside that body no further than a line or two from the place,
    /// mm, looked for up to [`BESIDE_LOOK_MM`].
    pub thickness_mm: f64,
}

/// How thick a neighbour is asked to be: two lines of a 0.4 mm nozzle, the
/// print check's minimum (`print::MINIMUM_MM`).
pub const BESIDE_LOOK_MM: f64 = 0.8;

/// What a thin reading on a screw thread's flank is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadReading {
    /// Across one tooth, between its two flanks, `depth_mm` from crest to
    /// root. The flanks enclose 60° less the lead angle, and the largest ball
    /// between them under the crest is √3 times the crest's width.
    Tooth { depth_mm: f64 },
    /// Between a flank and the flat a squared-off end leaves.
    End,
}

/// The width at which a drawn corner's point is measured: the print check's
/// floor, under which a 0.4 mm nozzle lays nothing (`print::FLOOR_MM`).
pub const CORNER_TIP_WIDTH_MM: f64 = 0.3;

/// A sharp corner one outline drew: both faces made by the same node, meeting
/// along a straight edge. Whether it is in the plane the part prints in is
/// the print check's to say, from `along` and the way up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DrawnCorner {
    /// The edge's direction, a unit vector.
    pub along: [f64; 3],
    /// How far from the point the corner stays narrower than
    /// [`CORNER_TIP_WIDTH_MM`], measured across it square to its edge: what a
    /// slicer stops short of. Absent past [`CORNER_TIP_SEARCH_MM`].
    pub tip_mm: f64,
}

/// How far from a drawn corner's point its width is looked for.
pub const CORNER_TIP_SEARCH_MM: f64 = 2.0;

fn one() -> usize {
    1
}
