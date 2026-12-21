//! Where a part is thinnest, as `measure_wall_thickness` answers it.

use super::*;

/// One place the part is thin, with both faces named.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThinSpot {
    /// `feather`: a sliver — real material thinning to a knife edge where two
    /// faces meet at a shallow angle, what a cut that grazed another feature
    /// leaves, and never intended. Its thickness is 0 because the material
    /// runs out to nothing on that edge: the thinnest material there is, not a
    /// measuring artefact and not an `edge` reading. `wall`: the ball touches two faces nearly opposite each other,
    /// or two that do not meet — a floor, a wall, a web. `edge`: the ball is
    /// wedged into a corner of 60° or more; every sharp edge and every round
    /// reads thin right beside itself, and this is that, listed last.
    pub kind: ThinKind,
    /// The diameter of the largest ball that fits inside the material while
    /// touching the surface at `at` — the wall thickness a mould or casting
    /// check means, and not the material along a line, which `probe_part`
    /// measures and which is longer through a slanted wall. For a place, its
    /// thinnest sample.
    pub thickness_mm: f64,
    /// The point on the surface this was measured from.
    pub at: [f64; 3],
    /// Where that ball touches the surface again: straight across a wall, off
    /// to one side where it is wedged into a corner.
    pub opposite: [f64; 3],
    /// The tag of the node whose surface `at` lies on, where one owns it. Same
    /// question, and the same answer, as a ray crossing's `surface_of`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_of: Option<String>,
    /// The tag of the surface across the wall. Read with `surface_of` it names
    /// the wall: `body` to `main_bore` is the material around a hole, and a
    /// thin one is a hole that is nearly through the side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite_surface_of: Option<String>,
    /// What each face is — `plane facing +z near (…)`, `cylinder r 1.40 along
    /// +z near (…)` — which names a face no tag does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite_surface: Option<String>,
    /// The angle between the two surfaces where the ball touches them: 0 for a
    /// wall with parallel faces, a few degrees of draft, 90 in a box's corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    /// How many thin samples this place groups, and the size of the box they
    /// span: a pocket floor thin all over and one thin corner differ here.
    pub samples: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent_mm: Option<[f64; 3]>,
    /// For a part in several bodies: which body this wall is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// For bodies in one `printedTogether`: the one that has room for a line
    /// against this place, so the printed object is not thin here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carried_by: Option<String>,
}

/// The kinds of thin reading, as a tool reply spells them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThinKind {
    Feather,
    Wall,
    Edge,
}

impl From<parcad_occt::ThinKind> for ThinKind {
    fn from(kind: parcad_occt::ThinKind) -> Self {
        match kind {
            parcad_occt::ThinKind::Feather => Self::Feather,
            parcad_occt::ThinKind::Wall => Self::Wall,
            parcad_occt::ThinKind::Edge => Self::Edge,
        }
    }
}

/// Where the part is thinnest, and how much of it is thin.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ThicknessReport {
    pub units: String,
    /// The thinnest place found that is neither an edge reading nor
    /// `carried_by` another body — one of those only when the part has nothing
    /// else. Absent only when nothing was measurable,
    /// which for a real part means something is wrong with the sweep rather
    /// than with the part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinnest: Option<ThinSpot>,
    /// Surface points measured, and points skipped as unusable. A sweep that
    /// discarded most of what it sampled is a weaker answer, and says so.
    pub samples: usize,
    pub discarded: usize,
    /// Every point of every face is within this of a sample on the same face:
    /// how wide a thin place the sweep alone can miss, where the searches in
    /// `note` do not reach.
    pub sample_spacing_mm: f64,
    /// Echoed back, because "0 below threshold" is meaningless without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold_mm: Option<f64>,
    /// How many samples were at or below `threshold_mm`, edges not counted — the
    /// number that separates one bad spot from a wall that is thin everywhere.
    pub below_threshold: usize,
    /// Samples at or below `threshold_mm` that only read thin beside a sharp edge.
    pub below_threshold_at_edges: usize,
    /// With a threshold: every thin sample grouped into the place it belongs to,
    /// feathers and walls thinnest first, then those `carried_by` another body,
    /// then up to three edges. Without one:
    /// the thinnest samples, spread across the part.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub thin_spots: Vec<ThinSpot>,
    /// Named bodies left out because they are surfaces, which have no
    /// material to be thick.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub surfaces_skipped: Vec<String>,
    /// Thin spots found and left out of the reply, the least thin ones, and
    /// how to see them.
    #[serde(skip_serializing_if = "is_zero")]
    pub unlisted_thin_spots: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// What the number is, and what is certain about it: which thin places
    /// are always found, and which only as finely as `sample_spacing_mm`.
    pub note: &'static str,
}

/// Samples a sweep fires by default. Enough to put a ray every hundredth of
/// the part's diagonal on a plate; a knurl wants more, and `max_samples`
/// lets a caller ask.
pub(super) const DEFAULT_THICKNESS_SAMPLES: usize = 6000;

/// Find the thinnest material in the part, and where it is.
///
/// The largest ball that fits in the material at every sampled surface point —
/// `parcad_occt::perceive` is the loop — and this names the two faces each
/// ball touches so the answer reads as "2.1 mm between `body` and `main_bore`"
/// rather than as a pair of coordinates. Measured on the exact solid,
/// treatments included: a rounded edge is in the number, not a caveat beside
/// it.
pub fn wall_thickness(
    doc: &Doc,
    threshold_mm: Option<f64>,
    max_samples: Option<usize>,
    budget: Option<std::time::Duration>,
) -> Result<ThicknessReport, String> {
    if let Some(t) = threshold_mm {
        if !(t > 0.0) || !t.is_finite() {
            return Err(format!(
                "threshold_mm must be a positive length in mm, not {t}"
            ));
        }
    }

    let spec = parcad_occt::Perceive {
        thickness: Some(parcad_occt::ThicknessSpec {
            // Clamped rather than rejected: the cost is a ball per sample, and
            // the useful range is narrow enough that a caller asking for a
            // million wants detail rather than an hour.
            max_samples: max_samples.unwrap_or(DEFAULT_THICKNESS_SAMPLES).clamp(200, 100_000),
            threshold_mm,
        }),
        ..Default::default()
    };
    let answer = perceive(doc, &spec, budget)?;
    let Some(report) = answer.thickness else {
        return Err("the kernel measured no thickness".to_string());
    };

    let spot = |s: &parcad_occt::ThicknessSample| ThinSpot {
        kind: s.kind.into(),
        thickness_mm: round_mm(s.thickness_mm),
        at: round_point(s.at),
        opposite: round_point(s.opposite),
        surface_of: s.tags.first().cloned(),
        opposite_surface_of: s.opposite_tags.first().cloned(),
        surface: s.surface.clone(),
        opposite_surface: s.opposite_surface.clone(),
        wedge_deg: s.wedge_deg.map(|d| (d * 10.0).round() / 10.0),
        samples: s.samples,
        extent_mm: s.extent_mm.map(round_point),
        body: s.body.clone(),
        carried_by: s.beside.as_ref().map(|b| b.body.clone()),
    };

    let mut held = ThicknessReport {
        units: doc.units.clone(),
        thinnest: report.min.as_ref().map(spot),
        samples: report.samples,
        discarded: report.discarded,
        sample_spacing_mm: round_mm(report.spacing_mm),
        threshold_mm,
        below_threshold: report.below_threshold,
        below_threshold_at_edges: report.below_threshold_at_edges,
        thin_spots: report.thin_spots.iter().map(spot).collect(),
        surfaces_skipped: report.surfaces_skipped.clone(),
        note: "a `feather` is a sliver of real material that thins to 0 mm at a knife edge: \
               the worst thing a part can have, listed first, and never an edge artefact. Each \
               thickness is the diameter of the largest ball that fits inside the \
               material touching the surface at `at`, measured on the exact solid with every \
               fillet and chamfer in it — across a slanted wall, not along a line through it, \
               so probe_part's first_solid_mm reads more there. Certain, whatever the sample \
               count: every edge whose two faces meet at under 60° with material between them \
               is listed as a `feather` at 0 mm, however short; and every wall thinner than threshold_mm (without one, \
               than the thinnest wall sampled) between two faces that do not meet is found, \
               and measured exactly where it is thinnest. Anything else — a wall across one \
               curved face, such as a thin pin — is found where it is wider than \
               sample_spacing_mm; raise max_samples to narrow that. Every sharp edge and \
               every round reads thin beside itself, as kind `edge`. A place `carried_by` another \
               body printed together with its own is thin in that one colour, and the printed object is not",
        unlisted_thin_spots: 0,
        more: None,
    };
    while !crate::reply_budget::fits(&held) && held.thin_spots.len() > 1 {
        held.thin_spots.pop();
        held.unlisted_thin_spots += 1;
    }
    if held.unlisted_thin_spots > 0 {
        held.more = Some(format!(
            "the {} least thin spots are not listed; a lower threshold_mm lists only the thinner places",
            held.unlisted_thin_spots
        ));
    }
    Ok(held)
}
