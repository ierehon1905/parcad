//! What a case asserts, and how an observation is judged against it.
//!
//! Every field of `Expect` is optional, so a case asserts only what it is
//! actually about: the shell case cares about volume,
//! the bracket case cares about topology counts, a refusal case cares about
//! neither. Fields left unset are recorded by `--update` and never checked.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How far an observation may sit from the recorded value before it is a
/// failure. `size_mm` is a real dimension: the kernel's answers are exact
/// surfaces, and the default is a hundredth of a millimetre.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tolerance {
    /// Absolute, in mm, applied per axis to `size`.
    pub size_mm: f64,
    /// Relative, in percent, applied to volume and area.
    pub volume_pct: f64,
    /// Relative, in percent. Triangle counts move with the OCCT version, so
    /// they are a drift signal, not a contract.
    pub triangles_pct: f64,
    /// Relative, in percent, for `stands_on_mm2`; `volume_pct` when absent. A
    /// part resting on a curve or a saddle stands on whichever triangles the
    /// mesher happened to lay near the bed, and that moves between compilers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_on_pct: Option<f64>,
    /// Absolute, in a motion's own unit (degrees or mm), for the poses a
    /// sweep reports: where a clearance is least, where two bodies first
    /// meet. A clearance constant over the range — a pin in its bore — is
    /// least everywhere, and the pose named for it is the sweep's choice.
    #[serde(default = "default_pose_tolerance")]
    pub pose: f64,
}

fn default_pose_tolerance() -> f64 {
    0.5
}

impl Tolerance {
    pub fn exact() -> Self {
        Self {
            size_mm: 0.01,
            volume_pct: 0.05,
            triangles_pct: 5.0,
            stands_on_pct: None,
            pose: default_pose_tolerance(),
        }
    }
}

/// The error variants a case can require. Mirrors `parcad_occt::OcctError`
/// without depending on its shape in the case files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefusalKind {
    /// The kernel understood and said no. The good kind.
    Rejected,
    /// The kernel died. Still a pass when that is the honest outcome — what is
    /// being asserted is that a breadcrumb comes back, not that OCCT survives.
    Crashed,
    TimedOut,
    Host,
    /// Refused before the kernel saw the part: the script threw, or the
    /// graph layer refused the document.
    Error,
}

/// A case that must fail, and how.
///
/// `message_contains` is the load-bearing half. "Refuse rather than approximate"
/// is only worth anything if the refusal names the fix, so the assertion is on
/// the words a reader needs, not merely on the fact of an error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Refusal {
    pub kind: RefusalKind,
    #[serde(default)]
    pub message_contains: Vec<String>,
    /// A value the refusal says it built, which the harness builds again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builds_with: Option<Suggestion>,
    /// The whole part, which a compiler whose kernel gets the case right builds
    /// instead of refusing. Anything else built still fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or_builds: Option<WholePart>,
}

/// Enough of a part to tell it from the same part with an input missing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WholePart {
    pub faces: usize,
    pub volume_mm3: f64,
    pub volume_pct: f64,
}

impl WholePart {
    pub fn matches(&self, observed: &Observed) -> bool {
        let mut off = Vec::new();
        pct_check(&mut off, "volume_mm3", self.volume_mm3, observed.volume_mm3, self.volume_pct);
        observed.watertight && observed.faces == Some(self.faces) && off.is_empty()
    }
}

/// A refusal that names a value "measured to build" is held to that promise
/// rather than to one compiler's number: the search finds 1.13 natively and
/// 0.94 under WebAssembly, and each must build where it was found.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    /// The words before the value; it is the number after the next `": "`.
    pub after: String,
    /// The graph field to write it into, wherever that field holds `refused`.
    pub field: String,
    pub refused: f64,
}

impl Suggestion {
    /// The suggested value, or why the message does not carry one.
    pub fn value(&self, message: &str) -> Result<f64, String> {
        let missing = || format!("the refusal names no value after {:?}", self.after);
        let (_, rest) = message.split_once(self.after.as_str()).ok_or_else(missing)?;
        let (_, rest) = rest.split_once(": ").ok_or_else(missing)?;
        let number: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        number.parse().map_err(|_| missing())
    }

    /// The graph with every `field` equal to `refused` set to `value`, and how
    /// many were.
    pub fn apply(&self, graph: &mut serde_json::Value, value: f64) -> usize {
        match graph {
            serde_json::Value::Object(map) => map
                .iter_mut()
                .map(|(key, v)| {
                    if key == &self.field && v.as_f64() == Some(self.refused) {
                        *v = serde_json::json!(value);
                        1
                    } else {
                        self.apply(v, value)
                    }
                })
                .sum(),
            serde_json::Value::Array(items) => items.iter_mut().map(|v| self.apply(v, value)).sum(),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Expect {
    /// Set when this case must fail. Mutually exclusive with the measurements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refuses: Option<Refusal>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<usize>,
    /// What the part stands on: the surface in its lowest plane, and how many
    /// patches it is in. Recorded for every measured case, because it is the
    /// one number that changes when a feature is placed on the wrong face of
    /// the part and nothing else does — see docs/PERCEPTION.md §6.
    /// Connected pieces of surface. One for a part; the count that says a
    /// part is several bars drawn together, which watertightness cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<usize>,
    /// Closed surfaces inside another: a shell's cavity. Recorded so a case
    /// that means to be hollow says so, and one that does not cannot become so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voids: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_on_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_on_patches: Option<usize>,
    /// A ceiling in place of `stands_on_mm2`, for a part that touches the bed
    /// at a point: its area is whichever triangles the mesher laid there, so
    /// the case bounds it by hand and `record` leaves it unrecorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands_on_under_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watertight: Option<bool>,

    /// OCCT's own face and edge counts, and the number of unique edge curves
    /// left after seam filtering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curves: Option<usize>,
    /// How many of those curves lie where two faces meet without a crease,
    /// which the window draws lighter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangent_curves: Option<usize>,
    /// For a part with a `{ fit }` section: the worst distance from a fitted
    /// point to the built curve, as the kernel reported it. Recorded so a
    /// case holds the fit to what it measured, and a fit that quietly
    /// loosened goes red.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation_mm: Option<f64>,
    /// The feature ids the DSL stamped on the graph, in its order: what a
    /// host older than the feature refuses by name. Never tolerated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Vec<String>>,
    /// For a part with a section curve drawn from a function: the loosest
    /// bound the script stated for any such curve, and `certified` or
    /// `estimated`. Recorded so a change to how the script bounds a curve —
    /// or one that quietly downgrades a proof to an estimate — goes red.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_bound_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_bound: Option<String>,
    /// For a part with a walled loft: `[min, max]` of the wall the kernel
    /// measured between the two skins. Recorded like `deviation_mm`, and
    /// derived by hand where the part has a closed form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loft_wall_mm: Option<[f64; 2]>,
    /// For a part with a ruled loft: how far its walls lie from the smooth
    /// loft through the same sections, as the kernel measured it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet_sag_mm: Option<f64>,
    /// For a part with a `smooth()`: the largest step in normal curvature
    /// where a blend meets its faces, per mm, as the kernel measured it on the
    /// built solid and rounded up to 1e-6. 0 is curvature continuous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curvature_jump_per_mm: Option<f64>,

    /// `surface` or `mixed` for a part with a surface body; absent for a
    /// solid, which is what every case written before surfaces is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A surface's free edges, their count and total length along the exact
    /// curves, summed over its surface bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_edges: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_edge_length_mm: Option<f64>,
    /// `[min, max]` of every `thicken` measured through its solid, and of
    /// every `offsetSurface` measured between the two surfaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickened_mm: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<[f64; 2]>,

    /// Where each named feature sits, as `[min_x, min_y, min_z, max_x, max_y,
    /// max_z]` per tag: the exact bounds of the faces the kernel's lineage
    /// gives that tag, the same numbers `tag_extents` carries on the wire.
    ///
    /// The check nothing else here makes. Volume, area and topology are all
    /// invariant under moving a feature to the wrong end of the part, and a
    /// script that does exactly that passes every other line in this struct —
    /// docs/PERCEPTION.md §3 has the model car it was found on.
    ///
    /// Opt-in per case, and `record` leaves it alone unless the case already
    /// has it: a six-number block per tag in every file would bury the one
    /// number most of them are actually about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<BTreeMap<String, [f64; 6]>>,

    /// Each edge treatment the reply reports, in dependency order: its op,
    /// the edge count `.expect({ count })` is written from, and the warning
    /// when its selector caught inside and outside corners together. Held
    /// exactly, the warning word for word. Opt-in per case like `tags`, and
    /// recorded unasked when a treatment's corners are mixed, so a warning
    /// once seen is pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub treatments: Option<Vec<TreatmentExpect>>,

    /// Each place the reply says the edge finish is not carried through
    /// (`uneven_finish`): its kind, its sentence word for word, its body and
    /// where. Unlike the fields around it, leaving this out is a claim: the
    /// part has none, and a line the case does not list goes red. Recorded
    /// by `--update` whenever the build reports any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uneven_finish: Option<Vec<UnevenExpect>>,

    /// Each pair of alike holes the reply says stands unmirrored
    /// (`symmetry.unmirrored`), its sentence word for word, places and all.
    /// Leaving this out is a claim, as `uneven_finish` is: the part has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmirrored: Option<Vec<String>>,

    /// Each frame the part names (`anchors` in the reply): where it is, its
    /// z, and its origin's distance from its body's surface. Leaving this
    /// out is a claim, as `unmirrored` is: the part names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchors: Option<Vec<AnchorExpect>>,

    /// Each kind of hole the part's hole helpers sized (`holes` in the
    /// reply): how many a cut made, the diameter measured on their walls,
    /// what was drawn and where it came from. Leaving this out is a claim:
    /// the part sizes no hole with a helper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<HoleExpect>>,

    /// Each named body of a part that returns several, measured alone.
    /// Recorded whenever the part has bodies, because a body's own
    /// `pieces` is the one number that tells an accidental split from a
    /// second body that was meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_bodies: Option<BTreeMap<String, BodyExpect>>,
    /// How each pair of named bodies sits, keyed `"a/b"` in the script's
    /// order: the verdict, and the clearance or the shared volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between_bodies: Option<BTreeMap<String, BetweenExpect>>,
    /// Measure the body pairs again as a server out of kernel time does,
    /// over several requests on workers that hold nothing, and require every
    /// pair to come out as the one evaluate measured it. Never written by
    /// `--update`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pairs_carried_over: bool,
    /// The part's own `checks`, judged as `evaluate_part` judges them: how
    /// many hold, and each that does not with what was measured. Recorded
    /// whenever the part carries checks; a check that quietly starts
    /// passing, or failing by a different number, goes red.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksExpect>,
    /// The verdict on the part's brief, and what the envelope and budget
    /// measured. Recorded only for a part that declares one — every other
    /// reply's brief is the same nudge sentence, which is a fact about the
    /// host and not about the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<BriefExpect>,
    /// Every cut that took material from a named feature besides its
    /// target, keyed `"cut/feature"`, with the mm³ it took held to
    /// `volume_pct`. Recorded whenever the part has any: a nick that grows,
    /// shrinks or vanishes goes red, and so does a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collisions: Option<BTreeMap<String, CollisionExpect>>,
    /// Each body's overhang as it prints, keyed by body (`part` for one
    /// solid): the unsupported mm², bed mm² and support mm³ in its declared
    /// orientation, held to `volume_pct`, and its face and bridge counts
    /// exactly. Recorded whenever any body overhangs, declares an
    /// orientation or is measured at an angle the brief states; a lip that
    /// stops overhanging goes red.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang: Option<BTreeMap<String, OverhangExpect>>,

    /// Other scripts laid against the part with `check_fit`. Each is asked
    /// twice on the worker that has just evaluated the part, so the second
    /// answer is built from that worker's cache; `--update` records the first
    /// and holds the second to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fits: Vec<FitExpect>,

    /// Closed forms measured on the exact solid: rays, points and a thickness
    /// sweep. Opt-in per case, and never written by `--update` —
    /// every number here is derived by hand and the case's `why` says how, so
    /// a drift is a defect rather than a value to re-record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perception: Option<PerceptionExpect>,

    /// Which ops made a face, for the faces a case points at. Every measured
    /// case is already held to the rule that each face names a chain of
    /// nodes, each an input of the next, up to its body's root; this pins
    /// which chain. Written by hand and never by `--update`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_by: Vec<MadeByExpect>,

    /// Pictures drawn the way `evaluate_part` draws them, held to numbers
    /// derived by hand: a tag's share of a view, a cut face's area, a region
    /// of a section that must be capped. Never written by `--update`, like
    /// `perception`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub renders: Vec<RenderExpect>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Tolerance>,

    /// Seconds the kernel may take on this case, for a part known to need
    /// more than the host's default (`PARCAD_OCCT_TIMEOUT`, or 20), which
    /// still applies when it is longer. The harness warns when a case spends
    /// over half its budget, so a slow case is seen before it flakes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<f64>,

    /// What the case's mesh is for: `overview` meshes it as a reply, its
    /// views and the chat viewer do (docs/GOTCHAS.md, "A part seen whole is
    /// meshed to its size"); absent, as a window draws it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_for: Option<parcad_occt::MeshFor>,
    /// For a case with `mesh_for`: the deflection the reply says its mesh was
    /// held to, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_mm: Option<f64>,

    /// Set when this expectation is known not to hold, with the reason.
    ///
    /// A corpus that is green because the wrong answers were written down as
    /// expected values is worse than no corpus. This keeps a real defect
    /// visible and out of the exit code at the same time — and a case that
    /// starts passing while still marked fails, so the marker cannot outlive
    /// the bug.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_defect: Option<String>,
    /// The platforms `known_defect` holds on, as `os-arch` (`linux-x86_64`);
    /// empty for every platform. Elsewhere the case must pass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_defect_on: Vec<String>,
}

impl Expect {
    pub fn tolerance_or(&self, fallback: Tolerance) -> Tolerance {
        self.tolerance.clone().unwrap_or(fallback)
    }
}

/// What the perception primitives must report for a part. Rays and points
/// are exact intersections and distances and are held to `size_mm`; a
/// thickness minimum is a sampled one and carries its own tolerance.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PerceptionExpect {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rays: Vec<RayExpect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<PointExpect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<ThicknessExpect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RayExpect {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    /// How many surface crossings the line makes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crossings: Option<usize>,
    /// The first complete run of material along it, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_solid_mm: Option<f64>,
    /// All the material along it, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid_mm: Option<f64>,
    /// The nearest tag of each face crossed, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointExpect {
    pub at: [f64; 3],
    /// `inside`, `outside` or `on_boundary`.
    pub state: String,
    /// Signed distance to the boundary, mm: negative inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_mm: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessExpect {
    /// Samples to fire; the sweep's default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_samples: Option<usize>,
    /// The thinnest sample must be within `tolerance_mm` of this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    /// Or within these bounds, for a minimum whose closed form is a limit the
    /// samples approach rather than land on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most_mm: Option<f64>,
    #[serde(default = "default_thickness_tolerance")]
    pub tolerance_mm: f64,
    /// The nearest tags of the two faces the thinnest wall lies between,
    /// in either order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    /// The process minimum to sweep with; without it the sweep only looks
    /// for the thinnest place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_mm: Option<f64>,
    /// What the thinnest place is: `wall`, `feather` or `edge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The angle the two faces enclose there, degrees, to a tenth of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    /// How many places below `threshold_mm` are not edge readings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<usize>,
    /// Whether the thinnest place is a corner one outline drew
    /// (`ThicknessSample::corner`) rather than two features that met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<bool>,
    /// How far from that corner's point it is narrower than the floor, mm,
    /// within `tolerance_mm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_mm: Option<f64>,
}

fn default_thickness_tolerance() -> f64 {
    0.01
}

/// One view of the part, as a region map or a section, and what it must show.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderExpect {
    /// `iso`, `front`, `right`, `top`, `back`, `left` or `bottom`.
    pub view: String,
    /// Pixels per side, before the renderer's own supersampling.
    pub size: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<SectionExpect>,
    /// Each tag's share of the drawn surface, as `[at least, at most]`: the
    /// `fraction` a region map's legend reports.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_fraction: BTreeMap<String, [f64; 2]>,
    /// The cut face's area in mm², from its pixels and the plane's angle to
    /// the view, within `cut_area_pct`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_area_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_area_pct: Option<f64>,
    /// Model boxes, `[min_x, min_y, min_z, max_x, max_y, max_z]`: every pixel
    /// whose line of sight meets the section plane inside one is cut face.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_within: Vec<[f64; 6]>,
}

/// A section plane as `evaluate_part` takes one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionExpect {
    pub axis: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<String>,
}

/// Judge a perception reply against its expectation.
pub fn check_perception(
    expect: &PerceptionExpect,
    answer: &parcad_occt::Perceived,
    tol: &Tolerance,
) -> Vec<Mismatch> {
    let mut out = Vec::new();
    for (i, want) in expect.rays.iter().enumerate() {
        let Some(got) = answer.rays.get(i) else {
            out.push(Mismatch { field: format!("perception.rays[{i}]"), detail: "no answer".into() });
            continue;
        };
        if let Some(n) = want.crossings {
            if got.hits.len() != n {
                out.push(Mismatch {
                    field: format!("perception.rays[{i}].crossings"),
                    detail: format!("expected {n}, measured {}", got.hits.len()),
                });
            }
        }
        match (want.first_solid_mm, got.first_solid_mm) {
            (Some(w), Some(g)) => abs_check(&mut out, &format!("perception.rays[{i}].first_solid_mm"), w, g, tol.size_mm),
            (Some(w), None) => out.push(Mismatch {
                field: format!("perception.rays[{i}].first_solid_mm"),
                detail: format!("expected {w}, but the ray found no complete run of material"),
            }),
            (None, _) => {}
        }
        if let Some(w) = want.solid_mm {
            abs_check(&mut out, &format!("perception.rays[{i}].solid_mm"), w, got.solid_mm, tol.size_mm);
        }
        if let Some(want_surfaces) = &want.surfaces {
            let got_surfaces: Vec<&str> = got.hits.iter().map(|h| h.tags.first().map_or("", String::as_str)).collect();
            if got_surfaces != want_surfaces.iter().map(String::as_str).collect::<Vec<_>>() {
                out.push(Mismatch {
                    field: format!("perception.rays[{i}].surfaces"),
                    detail: format!("expected {want_surfaces:?}, measured {got_surfaces:?}"),
                });
            }
        }
    }
    for (i, want) in expect.points.iter().enumerate() {
        let Some(got) = answer.points.get(i) else {
            out.push(Mismatch { field: format!("perception.points[{i}]"), detail: "no answer".into() });
            continue;
        };
        let state = match got.state {
            parcad_occt::protocol::PointWhere::Inside => "inside",
            parcad_occt::protocol::PointWhere::Outside => "outside",
            parcad_occt::protocol::PointWhere::OnBoundary => "on_boundary",
        };
        if state != want.state {
            out.push(Mismatch {
                field: format!("perception.points[{i}].state"),
                detail: format!("expected {}, measured {state}", want.state),
            });
        }
        if let Some(w) = want.distance_mm {
            abs_check(&mut out, &format!("perception.points[{i}].distance_mm"), w, got.distance_mm, tol.size_mm);
        }
    }
    if let Some(want) = &expect.thickness {
        match answer.thickness.as_ref().and_then(|t| t.min.as_ref()) {
            None => out.push(Mismatch { field: "perception.thickness".into(), detail: "nothing was measured".into() }),
            Some(min) => {
                if let Some(w) = want.min_mm {
                    abs_check(&mut out, "perception.thickness.min_mm", w, min.thickness_mm, want.tolerance_mm);
                }
                if let Some(lo) = want.at_least_mm {
                    if min.thickness_mm < lo - want.tolerance_mm {
                        out.push(Mismatch {
                            field: "perception.thickness.at_least_mm".into(),
                            detail: format!("expected at least {lo}, measured {:.4}", min.thickness_mm),
                        });
                    }
                }
                if let Some(hi) = want.at_most_mm {
                    if min.thickness_mm > hi + want.tolerance_mm {
                        out.push(Mismatch {
                            field: "perception.thickness.at_most_mm".into(),
                            detail: format!("expected at most {hi}, measured {:.4}", min.thickness_mm),
                        });
                    }
                }
                if let Some(kind) = &want.kind {
                    let got = format!("{:?}", min.kind).to_lowercase();
                    if &got != kind {
                        out.push(Mismatch {
                            field: "perception.thickness.kind".into(),
                            detail: format!("expected {kind}, measured {got} at {:?}", min.at),
                        });
                    }
                }
                if let Some(w) = want.wedge_deg {
                    match min.wedge_deg {
                        Some(got) => abs_check(&mut out, "perception.thickness.wedge_deg", w, got, 0.1),
                        None => out.push(Mismatch {
                            field: "perception.thickness.wedge_deg".into(),
                            detail: "no angle was measured".into(),
                        }),
                    }
                }
                if let Some(drawn) = want.drawn {
                    if min.corner.is_some() != drawn {
                        out.push(Mismatch {
                            field: "perception.thickness.drawn".into(),
                            detail: format!("expected {}a drawn corner at {:?}, measured {:?}", if drawn { "" } else { "no " }, min.at, min.corner),
                        });
                    }
                }
                if let Some(tip) = want.tip_mm {
                    match min.corner {
                        Some(c) => abs_check(&mut out, "perception.thickness.tip_mm", tip, c.tip_mm, want.tolerance_mm),
                        None => out.push(Mismatch {
                            field: "perception.thickness.tip_mm".into(),
                            detail: "the thinnest place is no drawn corner".into(),
                        }),
                    }
                }
                if let Some(places) = want.places {
                    let got = answer
                        .thickness
                        .as_ref()
                        .map_or(0, |t| t.thin_spots.iter().filter(|s| s.kind != parcad_occt::ThinKind::Edge).count());
                    if got != places {
                        out.push(Mismatch {
                            field: "perception.thickness.places".into(),
                            detail: format!("expected {places} places that are not edges, measured {got}"),
                        });
                    }
                }
                if let Some(between) = &want.between {
                    let mut got = [
                        min.tags.first().cloned().unwrap_or_default(),
                        min.opposite_tags.first().cloned().unwrap_or_default(),
                    ];
                    got.sort();
                    let mut want_sorted = between.clone();
                    want_sorted.sort();
                    if got != want_sorted {
                        out.push(Mismatch {
                            field: "perception.thickness.between".into(),
                            detail: format!("expected {between:?}, measured {got:?} at {:?}", min.at),
                        });
                    }
                }
            }
        }
    }
    out
}

/// One named body's own measurements. Held to the same tolerances as the
/// part's: `size_mm` per axis, `volume_pct` on volume, exact topology.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyExpect {
    /// A `.reference()` body: measured, drawn, in no file and no whole-part number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    pub size: [f64; 3],
    pub volume_mm3: f64,
    pub faces: usize,
    pub edges: usize,
    pub watertight: bool,
    /// Free-standing pieces inside this body: one when it is intact.
    pub pieces: usize,
    pub voids: usize,
}

/// Two named bodies against each other, on the exact solids.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BetweenExpect {
    /// `clear`, `touching` or `interfering`.
    pub verdict: String,
    /// Absent when the two overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    pub interference_mm3: f64,
    /// How far one reaches into the other, mm; recorded only where they
    /// interfere. A volume that holds while this moves is a pair whose
    /// overlap changed shape, which is what a catch is designed by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// The surface they share, mm², and its patches; only where they touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_patches: Option<usize>,
    /// How far apart they are beside that contact, mm: a lip to its wall.
    /// Only where they touch and two of their faces look across a gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// The round body of one sunk into a smaller round hole of the other;
    /// only where they interfere so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press_fit: Option<PressFitExpect>,
}

/// A press fit as the kernel measured it: which body holds the bore, the
/// two cylinders, how far they overlap along their axis, and whether the
/// bore's body is whole round it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PressFitExpect {
    pub hole: String,
    pub pin: String,
    pub bore_radius_mm: f64,
    pub pin_radius_mm: f64,
    pub interference_mm: f64,
    pub length_mm: f64,
    pub ring_closed: bool,
    /// Absent for a bore in a body that is not printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_along_print: Option<bool>,
    pub seats: usize,
}

impl PressFitExpect {
    pub fn of(fit: &parcad_occt::PressFit) -> Self {
        Self {
            hole: fit.hole.clone(),
            pin: fit.pin.clone(),
            bore_radius_mm: fit.bore_radius_mm,
            pin_radius_mm: fit.pin_radius_mm,
            interference_mm: fit.interference_mm,
            length_mm: fit.length_mm,
            ring_closed: fit.ring_closed,
            axis_along_print: fit.axis_along_print,
            seats: fit.seats,
        }
    }

    /// As a case records it: each length to the micron.
    fn recorded(&self) -> Self {
        Self {
            bore_radius_mm: round3(self.bore_radius_mm),
            pin_radius_mm: round3(self.pin_radius_mm),
            interference_mm: round3(self.interference_mm),
            length_mm: round3(self.length_mm),
            ..self.clone()
        }
    }
}

/// The makers of the face whose centroid is `at`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MadeByExpect {
    pub at: [f64; 3],
    /// One chain per maker, each from the op that made the face to its
    /// body's root, by op name as the graph spells it. Names rather than
    /// node ids, which move whenever the DSL lowers a script differently.
    pub chains: Vec<Vec<String>>,
}

/// How far a face's centroid may lie from where a case says it is.
const MADE_BY_AT_MM: f64 = 1e-2;

fn check_made_by(expect: &[MadeByExpect], observed: &Observed) -> Vec<Mismatch> {
    let mut out: Vec<Mismatch> = observed
        .made_by_faults
        .iter()
        .take(5)
        .map(|fault| Mismatch { field: "made_by".into(), detail: fault.clone() })
        .collect();
    for (i, want) in expect.iter().enumerate() {
        let field = format!("made_by[{i}]");
        let distance = |at: &[f64; 3]| (0..3).map(|k| (at[k] - want.at[k]).powi(2)).sum::<f64>().sqrt();
        let Some((at, chains)) = observed.made_by.iter().min_by(|a, b| distance(&a.0).total_cmp(&distance(&b.0))) else {
            out.push(Mismatch { field, detail: "the reply describes no faces".into() });
            continue;
        };
        if distance(at) > MADE_BY_AT_MM {
            out.push(Mismatch {
                field,
                detail: format!("no face has its centroid at {:?}; the nearest is at {at:?}, {:.3} mm away", want.at, distance(at)),
            });
            continue;
        }
        let sorted = |chains: &[Vec<String>]| {
            let mut chains = chains.to_vec();
            chains.sort();
            chains
        };
        if sorted(chains) != sorted(&want.chains) {
            out.push(Mismatch { field, detail: format!("expected {:?}, the face at {at:?} was made by {chains:?}", want.chains) });
        }
    }
    out
}

/// One body's overhang as it prints, as the reply carries it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OverhangExpect {
    pub up: [f64; 3],
    /// The angle from the bed it was measured at, when the brief states one;
    /// absent for the default, so a case that records none is held to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_deg: Option<f64>,
    pub unsupported_mm2: f64,
    pub bed_mm2: f64,
    pub faces: usize,
    pub bridges: usize,
    /// What of its bridged ceilings no straight strand carries wall to wall,
    /// summed; absent for 0, a body whose ceilings bridge whole.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hanging_mm2: f64,
    /// What would face down with the body cut at its largest ceiling, each
    /// piece on its own bed; absent where no such cut is offered. Held where recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_mm2: Option<f64>,
    /// How many pieces that cut makes, both sides together. Held where recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_pieces: Option<usize>,
    /// What the pieces over that cut rest on those under it by, mm². Held where recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_joint_mm2: Option<f64>,
    /// What would face down with the round holes on their side pointed
    /// (`.teardropHoles()`); absent where none is offered. Held where recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardrop_mm2: Option<f64>,
    /// The same with `.teardropHoles({ on })` naming one tag, by tag. Opt-in
    /// per case like `tags`: `--update` refreshes it only where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardrop_on: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_mm3: Option<f64>,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl From<&parcad_occt::protocol::Overhang> for OverhangExpect {
    fn from(o: &parcad_occt::protocol::Overhang) -> Self {
        Self {
            up: o.up,
            threshold_deg: (o.threshold_deg != parcad_core::brief::OVERHANG_FROM_BED_DEG).then_some(o.threshold_deg),
            unsupported_mm2: o.unsupported_mm2,
            bed_mm2: o.bed_mm2,
            faces: o.face_count,
            bridges: o.bridges.len(),
            hanging_mm2: o.bridges.iter().map(|b| b.hanging_mm2).sum(),
            split_mm2: o.split.as_ref().map(|split| split.unsupported_mm2),
            split_pieces: o.split.as_ref().map(|split| split.under + split.over),
            split_joint_mm2: o.split.as_ref().map(|split| split.joint_mm2),
            teardrop_mm2: o.teardrop.as_ref().map(|t| t.unsupported_mm2),
            teardrop_on: o.teardrop.as_ref().map(|t| t.on.iter().map(|on| (on.tag.clone(), on.unsupported_mm2)).collect()),
            support_mm3: o.support_mm3,
        }
    }
}

/// What one cut took from a feature it was not for, as the reply carries it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CollisionExpect {
    /// The feature the cut was for.
    pub target: String,
    pub removed_mm3: f64,
}

/// One treatment as the reply reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TreatmentExpect {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixed_corners: Option<String>,
}

impl From<&parcad_evaluation::Treatment> for TreatmentExpect {
    fn from(treatment: &parcad_evaluation::Treatment) -> Self {
        Self { op: treatment.op.clone(), edges: treatment.edges, mixed_corners: treatment.mixed_corners.clone() }
    }
}

/// One anchor as the reply reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnchorExpect {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Held to a micron, as the script states it.
    pub origin: [f64; 3],
    pub z: [f64; 3],
    /// Held to a micron: 0 is the claim a frame declared on a face makes.
    pub off_surface_mm: f64,
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_points: Option<String>,
}

impl From<&parcad_evaluation::AnchorReport> for AnchorExpect {
    fn from(a: &parcad_evaluation::AnchorReport) -> Self {
        Self {
            name: a.name.clone(),
            body: a.body.clone(),
            origin: a.origin,
            z: a.z,
            off_surface_mm: a.off_surface_mm,
            side: a.side.map(str::to_string),
            z_points: a.z_points.map(str::to_string),
        }
    }
}

impl AnchorExpect {
    fn agrees_with(&self, other: &Self) -> bool {
        let near = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2e-3);
        (&self.name, &self.body, &self.side, &self.z_points) == (&other.name, &other.body, &other.side, &other.z_points)
            && near(&self.origin, &other.origin)
            && near(&self.z, &other.z)
            && (self.off_surface_mm - other.off_surface_mm).abs() <= 2e-3
    }
}

/// One kind of hole as the reply reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HoleExpect {
    pub hole: String,
    pub count: usize,
    /// Held to a micron: the coupon engraves this number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
    pub drawn_mm: f64,
    pub nominal_mm: f64,
    pub from: String,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub sideways: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A coupon row's trials, `[drawn, measured]`, each held to a micron:
    /// the measured number is the one engraved under the hole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trials: Vec<[f64; 2]>,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

impl From<&parcad_evaluation::HoleReport> for HoleExpect {
    fn from(h: &parcad_evaluation::HoleReport) -> Self {
        Self {
            hole: h.hole.clone(),
            count: h.count,
            measured_mm: h.measured_mm,
            drawn_mm: h.drawn_mm,
            nominal_mm: h.nominal_mm,
            from: h.from.clone(),
            sideways: h.sideways,
            note: h.note.clone(),
            trials: h.trials.iter().map(|t| [t.drawn_mm, t.measured_mm.unwrap_or(-1.0)]).collect(),
        }
    }
}

impl HoleExpect {
    fn agrees_with(&self, other: &Self) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-6;
        let measured = match (self.measured_mm, other.measured_mm) {
            (Some(a), Some(b)) => near(a, b),
            (a, b) => a == b,
        };
        (&self.hole, self.count, &self.from, self.sideways, &self.note) == (&other.hole, other.count, &other.from, other.sideways, &other.note)
            && measured
            && self.trials.len() == other.trials.len()
            && self.trials.iter().zip(&other.trials).all(|(a, b)| near(a[0], b[0]) && near(a[1], b[1]))
            && near(self.drawn_mm, other.drawn_mm)
            && near(self.nominal_mm, other.nominal_mm)
    }
}

/// One uneven-finish finding as the reply reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UnevenExpect {
    pub kind: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Held to a micron, not to `size_mm`: these are points on an edge.
    pub at: Vec<[f64; 3]>,
}

impl From<&parcad_evaluation::FinishFinding> for UnevenExpect {
    fn from(found: &parcad_evaluation::FinishFinding) -> Self {
        Self { kind: found.kind.to_string(), what: found.what.clone(), body: found.body.clone(), at: found.at.clone() }
    }
}

impl UnevenExpect {
    fn agrees_with(&self, other: &Self) -> bool {
        let near = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2e-3);
        (&self.kind, &self.what, &self.body) == (&other.kind, &other.what, &other.body)
            && self.at.len() == other.at.len()
            && self.at.iter().zip(&other.at).all(|(a, b)| near(a, b))
    }
}

/// A brief's verdict and the two numbers behind it. The verdict is held
/// word for word: it is the sentence a reader meets first, and a change to
/// its wording is a change to what the part says about itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BriefExpect {
    pub verdict: String,
    /// The part's own extent against its envelope, mm, held to `size_mm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope_over_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope_on: Option<String>,
    /// What it uses against its budget, cm³, held to `volume_pct`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_cm3: Option<f64>,
}

/// The verdict on a part's own checks, as the reply carries it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChecksExpect {
    pub passed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<FailedCheckExpect>,
    /// Each motion check's sweep, pass or fail: what it came nearest to,
    /// where, and what was proven. Lengths held to `size_mm`; a pose to
    /// `pose`, the sweep's own resolution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<MotionExpect>,
}

/// One motion check as the corpus pins it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MotionExpect {
    pub check: String,
    /// `passed`, `failed` or `uncertified`.
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// The pose of the least clearance or the deepest bite, in the motion's
    /// own unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// The clearance is the same over the whole range — a pin turning in its
    /// bore — so which pose the least is named at is the arithmetic's last
    /// bits, and differs between platforms: `at` is not compared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anywhere: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_above_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_from: Option<f64>,
}

impl From<&parcad_evaluation::checks::MotionReport> for MotionExpect {
    fn from(m: &parcad_evaluation::checks::MotionReport) -> Self {
        Self {
            check: m.check.clone(),
            verdict: m.verdict.to_string(),
            least_clearance_mm: m.least_clearance_mm,
            against: m.against.clone(),
            at: m.at_degrees.or(m.at_mm),
            certified_above_mm: m.certified_above_mm,
            deepest_mm: m.deepest_mm,
            touches_from: m.touches_from_degrees.or(m.touches_from_mm),
            anywhere: false,
        }
    }
}

/// One failing check: its sentence and its measurement, held to `size_mm`
/// for a length and `volume_pct` for a volume.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FailedCheckExpect {
    pub check: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_mm3: Option<f64>,
    /// What differs from the request, word for word: a `size: { is }`,
    /// `holes` or `feature` check's measurement is in its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mismatch: Option<String>,
}

impl From<&parcad_evaluation::ChecksReport> for ChecksExpect {
    fn from(report: &parcad_evaluation::ChecksReport) -> Self {
        Self {
            passed: report.passed,
            failed: report
                .failed
                .iter()
                .map(|f| FailedCheckExpect {
                    check: f.check.clone(),
                    measured_mm: f.measured_mm,
                    measured_mm3: f.measured_mm3,
                    mismatch: f.mismatch.clone(),
                })
                .collect(),
            motions: report.motions.iter().map(MotionExpect::from).collect(),
        }
    }
}

/// A reference script against the part, as `check_fit` reports it. Held like
/// a pair of bodies: lengths to `size_mm`, the shared volume to `volume_pct`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FitExpect {
    /// DSL script, relative to the repository root.
    pub reference: String,
    /// `clear`, `touching` or `interfering`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    /// Absent when the two overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interference_mm3: Option<f64>,
    /// `[min, max]` corners of each solid, as the reply carries them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_bounds: Option<[[f64; 3]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_bounds: Option<[[f64; 3]; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    /// DSL script, relative to the repository root. Cases run the script rather
    /// than a checked-in graph so that `dsl.ts` is under test too — a graph
    /// fixture goes stale silently, and one in this repo already had.
    pub script: String,
    /// The variant to build, of those the script's `partParams` declares; the
    /// one it opens as when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Why this case exists. Read by a human deciding whether a red result is a
    /// regression or an intended change.
    pub why: String,

    /// What the kernel must measure. Keyed `brep` in the file, from the years
    /// a case carried an `implicit` half beside it; a case without one asserts
    /// nothing about the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brep: Option<Expect>,
}

/// What actually came back.
#[derive(Debug, Clone)]
pub struct Observed {
    pub size: [f64; 3],
    /// `solid`, `surface` or `mixed`.
    pub kind: String,
    pub free_edges: usize,
    pub free_edge_length_mm: f64,
    pub thickened_mm: Option<[f64; 2]>,
    pub offset_mm: Option<[f64; 2]>,
    /// The mesh's enclosed volume, which means something only for a solid.
    pub volume_mm3: f64,
    pub area_mm2: f64,
    pub triangles: usize,
    pub watertight: bool,
    pub faces: Option<usize>,
    pub edges: Option<usize>,
    pub curves: Option<usize>,
    pub tangent_curves: Option<usize>,
    pub bodies: usize,
    pub voids: usize,
    pub stands_on: Option<parcad_core::mesh::BedContact>,
    /// The kernel's worst fit deviation, when the part fitted anything.
    pub deviation_mm: Option<f64>,
    /// The deflection the reply says its mesh was held to.
    pub resolution_mm: f64,
    pub requires: Vec<String>,
    /// What the part's curves drawn from a function state about themselves.
    pub curve_bound: Option<parcad_core::section::StatedBound>,
    pub loft_wall_mm: Option<[f64; 2]>,
    pub facet_sag_mm: Option<f64>,
    pub curvature_jump_per_mm: Option<f64>,
    /// Every tag's own box, and the ones no surface point could be found for.
    pub tags: BTreeMap<String, [f64; 6]>,
    pub unlocated_tags: Vec<String>,
    /// Each named body alone, and each pair of them; both empty for a
    /// one-solid part.
    pub named_bodies: BTreeMap<String, BodyExpect>,
    pub between_bodies: BTreeMap<String, BetweenExpect>,
    /// The part's own checks judged, when it carries any.
    pub checks: Option<ChecksExpect>,
    /// Its brief judged, when it declares one.
    pub brief: Option<BriefExpect>,
    /// Every cut into a feature besides its target, keyed `"cut/feature"`.
    pub collisions: BTreeMap<String, CollisionExpect>,
    /// Each edge treatment, as the reply reports it.
    pub treatments: Vec<TreatmentExpect>,
    /// Each place the edge finish is not carried through, as the reply reports it.
    pub uneven_finish: Vec<UnevenExpect>,
    /// Each unmirrored pair's sentence, as the reply reports it.
    pub unmirrored: Vec<String>,
    /// Each anchor, measured, as the reply reports it.
    pub anchors: Vec<AnchorExpect>,
    /// Each kind of hole a helper sized, measured, as the reply reports it.
    pub holes: Vec<HoleExpect>,
    /// Each body's overhang as it prints, keyed by body.
    pub overhang: BTreeMap<String, OverhangExpect>,
    /// Every face's centroid and the chains of ops that made it, by name.
    pub made_by: Vec<([f64; 3], Vec<Vec<String>>)>,
    /// `parcad_occt::protocol::made_by_faults` over the reply's faces.
    pub made_by_faults: Vec<String>,
}

/// One assertion that did not hold, phrased so the terminal line is enough to
/// act on without opening the case file.
#[derive(Debug, Clone)]
pub struct Mismatch {
    pub field: String,
    pub detail: String,
}

fn abs_check(out: &mut Vec<Mismatch>, field: &str, want: f64, got: f64, tol: f64) {
    let delta = (got - want).abs();
    if delta > tol {
        out.push(Mismatch {
            field: field.into(),
            detail: format!("expected {want:.3}, measured {got:.3} (off by {delta:.3}, tolerance {tol:.3})"),
        });
    }
}

/// Half the last digit `--update` keeps of an area or a volume: a value
/// recorded as 0.105 is held to that, never to 0.05 % of it.
const RECORDED_ROUNDING: f64 = 0.0005;

pub(crate) fn pct_check(out: &mut Vec<Mismatch>, field: &str, want: f64, got: f64, pct: f64) {
    // A recorded zero has no meaningful percentage; fall back to exact.
    let allowed = if want == 0.0 { 0.0 } else { (want.abs() * pct / 100.0).max(RECORDED_ROUNDING) };
    let delta = (got - want).abs();
    if delta > allowed {
        let off_pct = if want == 0.0 { f64::INFINITY } else { delta / want.abs() * 100.0 };
        out.push(Mismatch {
            field: field.into(),
            detail: format!(
                "expected {want:.3}, measured {got:.3} (off by {off_pct:.2}%, tolerance {pct:.2}%)"
            ),
        });
    }
}

/// Judge an observation. An empty result is a pass.
/// Each pair `want` names against the pair `got` measured, as `field.a/b`.
pub fn check_pairs(field: &str, want: &BTreeMap<String, BetweenExpect>, got: &BTreeMap<String, BetweenExpect>, tol: &Tolerance) -> Vec<Mismatch> {
    let mut out = Vec::new();
    for (pair, want) in want {
        let Some(got) = got.get(pair) else {
            out.push(Mismatch {
                field: format!("{field}.{pair}"),
                detail: "no such pair was measured".into(),
            });
            continue;
        };
        if want.verdict != got.verdict {
            out.push(Mismatch {
                field: format!("{field}.{pair}.verdict"),
                detail: format!("expected {}, measured {}", want.verdict, got.verdict),
            });
        }
        // A clearance is a length: the same tolerance as a size.
        match (want.clearance_mm, got.clearance_mm) {
            (Some(w), Some(g)) => abs_check(&mut out, &format!("{field}.{pair}.clearance_mm"), w, g, tol.size_mm),
            (None, None) => {}
            (w, g) => out.push(Mismatch {
                field: format!("{field}.{pair}.clearance_mm"),
                detail: format!("expected {w:?}, measured {g:?}"),
            }),
        }
        pct_check(&mut out, &format!("{field}.{pair}.interference_mm3"), want.interference_mm3, got.interference_mm3, tol.volume_pct);
        // A depth is a length; a contact is an area, held like a volume.
        match (want.depth_mm, got.depth_mm) {
            (Some(w), Some(g)) => abs_check(&mut out, &format!("{field}.{pair}.depth_mm"), w, g, tol.size_mm),
            (None, None) => {}
            (w, g) => out.push(Mismatch {
                field: format!("{field}.{pair}.depth_mm"),
                detail: format!("expected {w:?}, measured {g:?}"),
            }),
        }
        match (want.contact_mm2, got.contact_mm2) {
            (Some(w), Some(g)) => pct_check(&mut out, &format!("{field}.{pair}.contact_mm2"), w, g, tol.volume_pct),
            (None, None) => {}
            (w, g) => out.push(Mismatch {
                field: format!("{field}.{pair}.contact_mm2"),
                detail: format!("expected {w:?}, measured {g:?}"),
            }),
        }
        if want.contact_patches != got.contact_patches {
            out.push(Mismatch {
                field: format!("{field}.{pair}.contact_patches"),
                detail: format!("expected {:?}, measured {:?}", want.contact_patches, got.contact_patches),
            });
        }
        match (want.gap_mm, got.gap_mm) {
            (Some(w), Some(g)) => abs_check(&mut out, &format!("{field}.{pair}.gap_mm"), w, g, tol.size_mm),
            (None, None) => {}
            (w, g) => out.push(Mismatch {
                field: format!("{field}.{pair}.gap_mm"),
                detail: format!("expected {w:?}, measured {g:?}"),
            }),
        }
        match (&want.press_fit, &got.press_fit) {
            (Some(w), Some(g)) => {
                let field = format!("{field}.{pair}.press_fit");
                for (name, w, g) in [
                    ("bore_radius_mm", w.bore_radius_mm, g.bore_radius_mm),
                    ("pin_radius_mm", w.pin_radius_mm, g.pin_radius_mm),
                    ("interference_mm", w.interference_mm, g.interference_mm),
                    ("length_mm", w.length_mm, g.length_mm),
                ] {
                    abs_check(&mut out, &format!("{field}.{name}"), w, g, tol.size_mm);
                }
                let stated = |fit: &PressFitExpect| (fit.hole.clone(), fit.pin.clone(), fit.ring_closed, fit.axis_along_print, fit.seats);
                if stated(w) != stated(g) {
                    out.push(Mismatch {
                        field,
                        detail: format!("expected (hole, pin, ring_closed, axis_along_print, seats) {:?}, measured {:?}", stated(w), stated(g)),
                    });
                }
            }
            (None, None) => {}
            (w, g) => out.push(Mismatch {
                field: format!("{field}.{pair}.press_fit"),
                detail: format!("expected {w:?}, measured {g:?}"),
            }),
        }
    }
    out
}

pub fn check(expect: &Expect, observed: &Observed, fallback: Tolerance) -> Vec<Mismatch> {
    let tol = expect.tolerance_or(fallback);
    let mut out = Vec::new();

    if let Some(want) = expect.size {
        for (i, axis) in ["x", "y", "z"].iter().enumerate() {
            abs_check(&mut out, &format!("size.{axis}"), want[i], observed.size[i], tol.size_mm);
        }
    }
    out.extend(check_made_by(&expect.made_by, observed));
    let kind = expect.kind.as_deref().unwrap_or("solid");
    if kind != observed.kind {
        out.push(Mismatch {
            field: "kind".into(),
            detail: format!("expected a {kind}, measured a {}", observed.kind),
        });
    }
    if let Some(want) = expect.volume_mm3 {
        pct_check(&mut out, "volume_mm3", want, observed.volume_mm3, tol.volume_pct);
    }
    if let Some(want) = expect.free_edges {
        if want != observed.free_edges {
            out.push(Mismatch {
                field: "free_edges".into(),
                detail: format!("expected {want}, measured {}", observed.free_edges),
            });
        }
    }
    if let Some(want) = expect.free_edge_length_mm {
        pct_check(&mut out, "free_edge_length_mm", want, observed.free_edge_length_mm, tol.volume_pct);
    }
    for (field, want, got) in [
        ("thickened_mm", expect.thickened_mm, observed.thickened_mm),
        ("offset_mm", expect.offset_mm, observed.offset_mm),
    ] {
        match (want, got) {
            (Some([lo, hi]), Some([got_lo, got_hi])) => {
                abs_check(&mut out, &format!("{field} min"), lo, got_lo, 1e-3);
                abs_check(&mut out, &format!("{field} max"), hi, got_hi, 1e-3);
            }
            (Some(_), None) => out.push(Mismatch {
                field: field.into(),
                detail: "expected a measurement, but the part has nothing it measures".into(),
            }),
            _ => {}
        }
    }
    if let Some(want) = expect.bodies {
        if observed.bodies != want {
            out.push(Mismatch {
                field: "bodies".into(),
                detail: format!("expected {want}, measured {}", observed.bodies),
            });
        }
    }
    if let Some(want) = expect.voids {
        if observed.voids != want {
            out.push(Mismatch {
                field: "voids".into(),
                detail: format!("expected {want}, measured {}", observed.voids),
            });
        }
    }
    if let Some(want) = expect.stands_on_mm2 {
        let got = observed.stands_on.as_ref().map_or(0.0, |c| c.area_mm2);
        pct_check(&mut out, "stands_on_mm2", want, got, tol.stands_on_pct.unwrap_or(tol.volume_pct));
    }
    if let Some(ceiling) = expect.stands_on_under_mm2 {
        let got = observed.stands_on.as_ref().map_or(0.0, |c| c.area_mm2);
        if got > ceiling {
            out.push(Mismatch {
                field: "stands_on_under_mm2".into(),
                detail: format!("stands on {got:.3} mm², over the {ceiling} mm² the case derives"),
            });
        }
    }
    if let Some(want) = expect.stands_on_patches {
        let got = observed.stands_on.as_ref().map_or(0, |c| c.patches);
        if got != want {
            out.push(Mismatch {
                field: "stands_on_patches".into(),
                detail: format!("expected {want}, measured {got}"),
            });
        }
    }
    if let Some(want) = expect.area_mm2 {
        pct_check(&mut out, "area_mm2", want, observed.area_mm2, tol.volume_pct);
    }
    if let Some(want) = &expect.requires {
        if *want != observed.requires {
            out.push(Mismatch {
                field: "requires".into(),
                detail: format!("expected {want:?}, the graph requires {:?}", observed.requires),
            });
        }
    }
    if expect.curve_bound_mm.is_some() || expect.curve_bound.is_some() {
        match observed.curve_bound {
            Some(got) => {
                if let Some(want) = expect.curve_bound_mm {
                    // The bound is arithmetic in the script, so it repeats to
                    // far below this; a nanometre is room for bun versions.
                    abs_check(&mut out, "curve_bound_mm", want, got.mm, 1e-6);
                }
                let kind = if got.certified { "certified" } else { "estimated" };
                if let Some(want) = &expect.curve_bound {
                    if want != kind {
                        out.push(Mismatch {
                            field: "curve_bound".into(),
                            detail: format!("expected {want}, got {kind}"),
                        });
                    }
                }
            }
            None => out.push(Mismatch {
                field: "curve_bound_mm".into(),
                detail: "expected a stated bound, but the part draws no curve from a function".into(),
            }),
        }
    }
    if let Some(want) = expect.resolution_mm {
        abs_check(&mut out, "resolution_mm", want, observed.resolution_mm, 1e-9);
    }
    if let Some(want) = expect.deviation_mm {
        match observed.deviation_mm {
            // A micron: the fit is deterministic, and this is what a case
            // is for — the number read back from the part, not recomputed.
            Some(got) => abs_check(&mut out, "deviation_mm", want, got, 1e-3),
            None => out.push(Mismatch {
                field: "deviation_mm".into(),
                detail: format!("expected {want:.3}, but the part fitted nothing"),
            }),
        }
    }
    if let Some([lo, hi]) = expect.loft_wall_mm {
        match observed.loft_wall_mm {
            Some([got_lo, got_hi]) => {
                abs_check(&mut out, "loft_wall_mm min", lo, got_lo, 1e-3);
                abs_check(&mut out, "loft_wall_mm max", hi, got_hi, 1e-3);
            }
            None => out.push(Mismatch {
                field: "loft_wall_mm".into(),
                detail: format!("expected [{lo:.3}, {hi:.3}], but the part has no walled loft"),
            }),
        }
    }
    if let Some(want) = expect.facet_sag_mm {
        match observed.facet_sag_mm {
            Some(got) => abs_check(&mut out, "facet_sag_mm", want, got, 1e-3),
            None => out.push(Mismatch {
                field: "facet_sag_mm".into(),
                detail: format!("expected {want:.3}, but the part has no ruled loft"),
            }),
        }
    }
    if let Some(want) = expect.curvature_jump_per_mm {
        match observed.curvature_jump_per_mm {
            Some(got) => abs_check(&mut out, "curvature_jump_per_mm", want, got, 1e-6),
            None => out.push(Mismatch {
                field: "curvature_jump_per_mm".into(),
                detail: format!("expected {want:.1e}, but the part has no smooth()"),
            }),
        }
    }
    if let Some(want) = expect.triangles {
        pct_check(
            &mut out,
            "triangles",
            want as f64,
            observed.triangles as f64,
            tol.triangles_pct,
        );
    }
    if let Some(want) = expect.watertight {
        if want != observed.watertight {
            out.push(Mismatch {
                field: "watertight".into(),
                detail: format!("expected {want}, measured {}", observed.watertight),
            });
        }
    }

    // A tag that has moved, gone missing, or changed size. Checked against the
    // same per-axis tolerance as `size`, because that is what these are.
    if let Some(want) = &expect.tags {
        for (tag, want) in want {
            let Some(got) = observed.tags.get(tag) else {
                out.push(Mismatch {
                    field: format!("tags.{tag}"),
                    detail: if observed.unlocated_tags.iter().any(|t| t == tag) {
                        "no point of the finished surface belongs to it any more".into()
                    } else {
                        format!(
                            "the part has no such tag; it has {}",
                            observed.tags.keys().cloned().collect::<Vec<_>>().join(", ")
                        )
                    },
                });
                continue;
            };
            for (i, axis) in ["min.x", "min.y", "min.z", "max.x", "max.y", "max.z"]
                .iter()
                .enumerate()
            {
                abs_check(
                    &mut out,
                    &format!("tags.{tag}.{axis}"),
                    want[i],
                    got[i],
                    tol.size_mm,
                );
            }
        }
    }

    if let Some(want) = &expect.named_bodies {
        for (name, want) in want {
            let Some(got) = observed.named_bodies.get(name) else {
                out.push(Mismatch {
                    field: format!("named_bodies.{name}"),
                    detail: format!(
                        "the part has no such body; it has {}",
                        observed.named_bodies.keys().cloned().collect::<Vec<_>>().join(", ")
                    ),
                });
                continue;
            };
            for (i, axis) in ["x", "y", "z"].iter().enumerate() {
                abs_check(&mut out, &format!("named_bodies.{name}.size.{axis}"), want.size[i], got.size[i], tol.size_mm);
            }
            pct_check(&mut out, &format!("named_bodies.{name}.volume_mm3"), want.volume_mm3, got.volume_mm3, tol.volume_pct);
            for (field, want, got) in [
                ("faces", want.faces, got.faces),
                ("edges", want.edges, got.edges),
                ("pieces", want.pieces, got.pieces),
                ("voids", want.voids, got.voids),
                ("watertight", want.watertight as usize, got.watertight as usize),
            ] {
                if want != got {
                    out.push(Mismatch {
                        field: format!("named_bodies.{name}.{field}"),
                        detail: format!("expected {want}, measured {got}"),
                    });
                }
            }
        }
        for name in observed.named_bodies.keys() {
            if !want.contains_key(name) {
                out.push(Mismatch {
                    field: format!("named_bodies.{name}"),
                    detail: "the part has a body the case does not record".into(),
                });
            }
        }
    }
    if let Some(want) = &expect.between_bodies {
        out.extend(check_pairs("between_bodies", want, &observed.between_bodies, &tol));
    }
    if let Some(want) = &expect.brief {
        match &observed.brief {
            None => out.push(Mismatch {
                field: "brief".into(),
                detail: "expected a verdict on the part's brief; the script declares none".into(),
            }),
            Some(got) => {
                if want.verdict != got.verdict {
                    out.push(Mismatch {
                        field: "brief.verdict".into(),
                        detail: format!("expected {:?}, measured {:?}", want.verdict, got.verdict),
                    });
                }
                match (want.envelope_over_mm, got.envelope_over_mm) {
                    (Some(w), Some(g)) => abs_check(&mut out, "brief.envelope_over_mm", w, g, tol.size_mm),
                    (None, None) => {}
                    (w, g) => out.push(Mismatch {
                        field: "brief.envelope_over_mm".into(),
                        detail: format!("expected {w:?}, measured {g:?}"),
                    }),
                }
                if want.envelope_on != got.envelope_on {
                    out.push(Mismatch {
                        field: "brief.envelope_on".into(),
                        detail: format!("expected {:?}, measured {:?}", want.envelope_on, got.envelope_on),
                    });
                }
                match (want.budget_cm3, got.budget_cm3) {
                    (Some(w), Some(g)) => pct_check(&mut out, "brief.budget_cm3", w, g, tol.volume_pct),
                    (None, None) => {}
                    (w, g) => out.push(Mismatch {
                        field: "brief.budget_cm3".into(),
                        detail: format!("expected {w:?}, measured {g:?}"),
                    }),
                }
            }
        }
    }
    if let Some(want) = &expect.checks {
        match &observed.checks {
            None => out.push(Mismatch { field: "checks".into(), detail: "expected a verdict on the part's checks; the part carries none".into() }),
            Some(got) => {
                if want.passed != got.passed {
                    out.push(Mismatch { field: "checks.passed".into(), detail: format!("expected {}, got {}", want.passed, got.passed) });
                }
                let names = |c: &ChecksExpect| c.failed.iter().map(|f| f.check.clone()).collect::<Vec<_>>();
                if names(want) != names(got) {
                    out.push(Mismatch { field: "checks.failed".into(), detail: format!("expected {:?} to fail, got {:?}", names(want), names(got)) });
                } else {
                    for (w, g) in want.failed.iter().zip(&got.failed) {
                        let at = format!("checks.failed[{}]", w.check);
                        match (w.measured_mm, g.measured_mm) {
                            (Some(w), Some(g)) => abs_check(&mut out, &format!("{at}.measured_mm"), w, g, tol.size_mm),
                            (None, None) => {}
                            (w, g) => out.push(Mismatch { field: format!("{at}.measured_mm"), detail: format!("expected {w:?}, got {g:?}") }),
                        }
                        match (w.measured_mm3, g.measured_mm3) {
                            (Some(w), Some(g)) => pct_check(&mut out, &format!("{at}.measured_mm3"), w, g, tol.volume_pct),
                            (None, None) => {}
                            (w, g) => out.push(Mismatch { field: format!("{at}.measured_mm3"), detail: format!("expected {w:?}, got {g:?}") }),
                        }
                        if w.mismatch != g.mismatch {
                            out.push(Mismatch { field: format!("{at}.mismatch"), detail: format!("expected {:?}, got {:?}", w.mismatch, g.mismatch) });
                        }
                    }
                }
                let checks = |c: &ChecksExpect| c.motions.iter().map(|m| m.check.clone()).collect::<Vec<_>>();
                if checks(want) != checks(got) {
                    out.push(Mismatch { field: "checks.motions".into(), detail: format!("expected motions {:?}, got {:?}", checks(want), checks(got)) });
                } else {
                    for (w, g) in want.motions.iter().zip(&got.motions) {
                        let at = format!("checks.motions[{}]", w.check);
                        if w.verdict != g.verdict {
                            out.push(Mismatch { field: format!("{at}.verdict"), detail: format!("expected {}, got {}", w.verdict, g.verdict) });
                        }
                        if w.against != g.against {
                            out.push(Mismatch { field: format!("{at}.against"), detail: format!("expected {:?}, got {:?}", w.against, g.against) });
                        }
                        for (name, w, g, tolerance) in [
                            ("least_clearance_mm", w.least_clearance_mm, g.least_clearance_mm, tol.size_mm),
                            ("certified_above_mm", w.certified_above_mm, g.certified_above_mm, tol.size_mm),
                            ("deepest_mm", w.deepest_mm, g.deepest_mm, tol.size_mm),
                            ("at", if w.anywhere { g.at } else { w.at }, g.at, tol.pose),
                            ("touches_from", w.touches_from, g.touches_from, tol.pose),
                        ] {
                            match (w, g) {
                                (Some(w), Some(g)) => abs_check(&mut out, &format!("{at}.{name}"), w, g, tolerance),
                                (None, None) => {}
                                (w, g) => out.push(Mismatch { field: format!("{at}.{name}"), detail: format!("expected {w:?}, got {g:?}") }),
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(want) = &expect.treatments {
        if want != &observed.treatments {
            out.push(Mismatch {
                field: "treatments".into(),
                detail: format!("expected {want:?}, got {:?}", observed.treatments),
            });
        }
    }

    let want = expect.uneven_finish.as_deref().unwrap_or(&[]);
    if want.len() != observed.uneven_finish.len() || want.iter().zip(&observed.uneven_finish).any(|(w, g)| !w.agrees_with(g)) {
        out.push(Mismatch {
            field: "uneven_finish".into(),
            detail: if want.is_empty() {
                format!("a line the case does not list, and a case that lists none says the part has none: {:?}", observed.uneven_finish)
            } else {
                format!("expected {want:?}, got {:?}", observed.uneven_finish)
            },
        });
    }

    let want = expect.anchors.as_deref().unwrap_or(&[]);
    if want.len() != observed.anchors.len() || want.iter().zip(&observed.anchors).any(|(w, g)| !w.agrees_with(g)) {
        out.push(Mismatch {
            field: "anchors".into(),
            detail: if want.is_empty() {
                format!("an anchor the case does not list, and a case that lists none says the part names none: {:?}", observed.anchors)
            } else {
                format!("expected {want:?}, got {:?}", observed.anchors)
            },
        });
    }

    let want = expect.holes.as_deref().unwrap_or(&[]);
    if want.len() != observed.holes.len() || want.iter().zip(&observed.holes).any(|(w, g)| !w.agrees_with(g)) {
        out.push(Mismatch {
            field: "holes".into(),
            detail: if want.is_empty() {
                format!("a hole the case does not list, and a case that lists none says the part sizes none with a helper: {:?}", observed.holes)
            } else {
                format!("expected {want:?}, got {:?}", observed.holes)
            },
        });
    }

    let want = expect.unmirrored.as_deref().unwrap_or(&[]);
    if want != observed.unmirrored {
        out.push(Mismatch {
            field: "unmirrored".into(),
            detail: if want.is_empty() {
                format!("a pair the case does not list, and a case that lists none says the part has none: {:?}", observed.unmirrored)
            } else {
                format!("expected {want:?}, got {:?}", observed.unmirrored)
            },
        });
    }

    if let Some(want) = &expect.collisions {
        for (key, w) in want {
            match observed.collisions.get(key) {
                None => out.push(Mismatch {
                    field: format!("collisions.{key}"),
                    detail: format!(
                        "expected this cut to take {:.3} mm³ from that feature; the build reports {}",
                        w.removed_mm3,
                        if observed.collisions.is_empty() { "no collision".to_string() } else { observed.collisions.keys().cloned().collect::<Vec<_>>().join(", ") }
                    ),
                }),
                Some(g) => {
                    if g.target != w.target {
                        out.push(Mismatch { field: format!("collisions.{key}.target"), detail: format!("expected {:?}, got {:?}", w.target, g.target) });
                    }
                    pct_check(&mut out, &format!("collisions.{key}.removed_mm3"), w.removed_mm3, g.removed_mm3, tol.volume_pct);
                }
            }
        }
        for key in observed.collisions.keys() {
            if !want.contains_key(key) {
                out.push(Mismatch { field: format!("collisions.{key}"), detail: "a cut into a feature the case does not expect".into() });
            }
        }
    }

    if let Some(want) = &expect.overhang {
        for body in observed.overhang.keys().filter(|b| !want.contains_key(*b)) {
            out.push(Mismatch {
                field: format!("overhang.{body}"),
                detail: "this body was measured as it prints and the case records no overhang for it; a body made another way, bought or a reference is never measured".into(),
            });
        }
        for (body, w) in want {
            let Some(g) = observed.overhang.get(body) else {
                out.push(Mismatch { field: format!("overhang.{body}"), detail: "expected this body's overhang; the build reports none".into() });
                continue;
            };
            if w.up != g.up {
                out.push(Mismatch { field: format!("overhang.{body}.up"), detail: format!("expected {:?}, got {:?}", w.up, g.up) });
            }
            if w.threshold_deg != g.threshold_deg {
                let angle = |deg: Option<f64>| deg.map_or("the default".to_string(), |deg| format!("{deg}°"));
                out.push(Mismatch { field: format!("overhang.{body}.threshold_deg"), detail: format!("expected {}, measured at {}", angle(w.threshold_deg), angle(g.threshold_deg)) });
            }
            pct_check(&mut out, &format!("overhang.{body}.unsupported_mm2"), w.unsupported_mm2, g.unsupported_mm2, tol.volume_pct);
            pct_check(&mut out, &format!("overhang.{body}.bed_mm2"), w.bed_mm2, g.bed_mm2, tol.stands_on_pct.unwrap_or(tol.volume_pct));
            for (field, want, got) in [("faces", w.faces, g.faces), ("bridges", w.bridges, g.bridges)] {
                if want != got {
                    out.push(Mismatch { field: format!("overhang.{body}.{field}"), detail: format!("expected {want}, measured {got}") });
                }
            }
            pct_check(&mut out, &format!("overhang.{body}.hanging_mm2"), w.hanging_mm2, g.hanging_mm2, tol.volume_pct);
            match (w.split_mm2, g.split_mm2) {
                (Some(want), Some(got)) => pct_check(&mut out, &format!("overhang.{body}.split_mm2"), want, got, tol.volume_pct),
                (Some(want), None) => out.push(Mismatch { field: format!("overhang.{body}.split_mm2"), detail: format!("expected {want}, and no split is offered") }),
                (None, _) => {}
            }
            if let (Some(want), Some(got)) = (w.split_pieces, g.split_pieces) {
                if want != got {
                    out.push(Mismatch { field: format!("overhang.{body}.split_pieces"), detail: format!("expected {want}, got {got}") });
                }
            }
            if let (Some(want), Some(got)) = (w.split_joint_mm2, g.split_joint_mm2) {
                pct_check(&mut out, &format!("overhang.{body}.split_joint_mm2"), want, got, tol.volume_pct);
            }
            match (w.teardrop_mm2, g.teardrop_mm2) {
                (Some(want), Some(got)) => pct_check(&mut out, &format!("overhang.{body}.teardrop_mm2"), want, got, tol.volume_pct),
                (Some(want), None) => out.push(Mismatch { field: format!("overhang.{body}.teardrop_mm2"), detail: format!("expected {want}, and no teardrop is offered") }),
                (None, _) => {}
            }
            if let Some(want) = &w.teardrop_on {
                let got = g.teardrop_on.clone().unwrap_or_default();
                for (tag, want) in want {
                    match got.get(tag) {
                        Some(got) => pct_check(&mut out, &format!("overhang.{body}.teardrop_on.{tag}"), *want, *got, tol.volume_pct),
                        None => out.push(Mismatch { field: format!("overhang.{body}.teardrop_on.{tag}"), detail: format!("expected {want}, and no teardrop is offered on {tag:?}") }),
                    }
                }
                for tag in got.keys().filter(|tag| !want.contains_key(*tag)) {
                    out.push(Mismatch { field: format!("overhang.{body}.teardrop_on.{tag}"), detail: "a teardrop on this tag is offered and the case records none".into() });
                }
            }
            match (w.support_mm3, g.support_mm3) {
                (Some(want), Some(got)) => pct_check(&mut out, &format!("overhang.{body}.support_mm3"), want, got, tol.volume_pct),
                (None, None) => {}
                (want, got) => out.push(Mismatch { field: format!("overhang.{body}.support_mm3"), detail: format!("expected {want:?}, got {got:?}") }),
            }
        }
    }

    // Topology counts are exact integers or nothing. A face count that is
    // "close" is a different part.
    for (field, want, got) in [
        ("faces", expect.faces, observed.faces),
        ("edges", expect.edges, observed.edges),
        ("curves", expect.curves, observed.curves),
        ("tangent_curves", expect.tangent_curves, observed.tangent_curves),
    ] {
        let Some(want) = want else { continue };
        match got {
            None => out.push(Mismatch {
                field: field.into(),
                detail: format!("expected {want}, but no topology was reported"),
            }),
            Some(got) if got != want => out.push(Mismatch {
                field: field.into(),
                detail: format!("expected {want}, measured {got}"),
            }),
            Some(_) => {}
        }
    }

    out
}

/// Judge one `check_fit` answer; `label` names which asking it was.
pub fn check_fit(want: &FitExpect, got: &parcad_occt::FitReport, label: &str, tol: &Tolerance) -> Vec<Mismatch> {
    let mut out = Vec::new();
    if let Some(verdict) = &want.verdict {
        if verdict != &got.verdict {
            out.push(Mismatch {
                field: format!("{label}.verdict"),
                detail: format!("expected {verdict}, measured {}", got.verdict),
            });
        }
    }
    match (want.clearance_mm, got.clearance_mm) {
        (Some(w), Some(g)) => abs_check(&mut out, &format!("{label}.clearance_mm"), w, g, tol.size_mm),
        (Some(w), None) => out.push(Mismatch {
            field: format!("{label}.clearance_mm"),
            detail: format!("expected {w:.3}, but the two overlap"),
        }),
        (None, _) => {}
    }
    if let Some(w) = want.interference_mm3 {
        pct_check(&mut out, &format!("{label}.interference_mm3"), w, got.interference_mm3, tol.volume_pct);
    }
    for (name, want, got) in [
        ("part_bounds", want.part_bounds, got.part_bounds),
        ("reference_bounds", want.reference_bounds, got.reference_bounds),
    ] {
        let Some(want) = want else { continue };
        for (corner, (want, got)) in ["min", "max"].iter().zip(want.iter().zip(&got)) {
            for (axis, (w, g)) in ["x", "y", "z"].iter().zip(want.iter().zip(got)) {
                abs_check(&mut out, &format!("{label}.{name}.{corner}.{axis}"), *w, *g, tol.size_mm);
            }
        }
    }
    out
}

/// Overwrite a fit's measurements with an answer, keeping its reference.
pub fn record_fit(want: &mut FitExpect, got: &parcad_occt::FitReport) {
    want.verdict = Some(got.verdict.clone());
    want.clearance_mm = got.clearance_mm.map(round3);
    want.interference_mm3 = Some(round3(got.interference_mm3));
    want.part_bounds = Some(got.part_bounds.map(|corner| corner.map(round3)));
    want.reference_bounds = Some(got.reference_bounds.map(|corner| corner.map(round3)));
}

/// Judge a failure against a required refusal.
pub fn check_refusal(refusal: &Refusal, kind: RefusalKind, message: &str) -> Vec<Mismatch> {
    let mut out = Vec::new();
    if kind != refusal.kind {
        out.push(Mismatch {
            field: "refusal.kind".into(),
            detail: format!("expected {:?}, got {kind:?}: {message}", refusal.kind),
        });
    }
    for needle in &refusal.message_contains {
        if !message.contains(needle.as_str()) {
            out.push(Mismatch {
                field: "refusal.message".into(),
                detail: format!("expected the message to contain {needle:?}; it said: {message}"),
            });
        }
    }
    // The host names the script line from the node, so a build refusal without one points nowhere.
    if kind == RefusalKind::Rejected && !message.contains("node ") {
        out.push(Mismatch {
            field: "refusal.node".into(),
            detail: format!("the kernel refused without naming a node, so no script line can be named: {message}"),
        });
    }
    out
}

/// Overwrite the measurements with what was observed, leaving `why` and any
/// explicit tolerance alone.
pub fn record(expect: &mut Expect, observed: &Observed) {
    let solid = observed.kind == "solid";
    expect.kind = (!solid).then(|| observed.kind.clone());
    expect.size = Some(observed.size.map(round3));
    // A surface's mesh encloses nothing: its "volume" is a number of the
    // origin's choosing, and its watertightness is false by definition.
    expect.volume_mm3 = solid.then(|| round3(observed.volume_mm3));
    expect.area_mm2 = Some(round3(observed.area_mm2));
    expect.triangles = Some(observed.triangles);
    expect.watertight = solid.then_some(observed.watertight);
    expect.free_edges = (observed.kind != "solid").then_some(observed.free_edges);
    expect.free_edge_length_mm = (observed.kind != "solid").then(|| round3(observed.free_edge_length_mm));
    expect.thickened_mm = observed.thickened_mm.map(|w| w.map(|d| (d * 1e4).round() / 1e4));
    expect.offset_mm = observed.offset_mm.map(|w| w.map(|d| (d * 1e4).round() / 1e4));
    expect.bodies = Some(observed.bodies);
    expect.voids = Some(observed.voids);
    if expect.stands_on_under_mm2.is_none() {
        expect.stands_on_mm2 = observed.stands_on.as_ref().filter(|_| solid).map(|c| round3(c.area_mm2));
    }
    expect.stands_on_patches = observed.stands_on.as_ref().filter(|_| solid).map(|c| c.patches);
    expect.faces = observed.faces;
    expect.edges = observed.edges;
    expect.curves = observed.curves;
    expect.tangent_curves = observed.tangent_curves;
    expect.deviation_mm = observed.deviation_mm.map(|d| (d * 1e4).round() / 1e4);
    expect.resolution_mm = expect.mesh_for.map(|_| observed.resolution_mm);
    expect.requires = (!observed.requires.is_empty()).then(|| observed.requires.clone());
    expect.curve_bound_mm = observed.curve_bound.map(|b| b.mm);
    expect.curve_bound = observed.curve_bound.map(|b| if b.certified { "certified" } else { "estimated" }.to_string());
    expect.loft_wall_mm = observed.loft_wall_mm.map(|w| w.map(|d| (d * 1e4).round() / 1e4));
    expect.facet_sag_mm = observed.facet_sag_mm.map(|d| (d * 1e4).round() / 1e4);
    expect.curvature_jump_per_mm = observed.curvature_jump_per_mm.map(|d| (d * 1e6).ceil() / 1e6);
    // Bodies are recorded whenever the part has them: a case about a part in
    // several bodies is about those bodies.
    expect.named_bodies = (!observed.named_bodies.is_empty()).then(|| {
        observed
            .named_bodies
            .iter()
            .map(|(name, b)| {
                (
                    name.clone(),
                    BodyExpect {
                        size: b.size.map(round3),
                        volume_mm3: round3(b.volume_mm3),
                        ..b.clone()
                    },
                )
            })
            .collect()
    });
    expect.collisions = (!observed.collisions.is_empty()).then(|| {
        observed
            .collisions
            .iter()
            .map(|(key, c)| (key.clone(), CollisionExpect { target: c.target.clone(), removed_mm3: round3(c.removed_mm3) }))
            .collect()
    });
    let opted_on: Vec<String> = expect.overhang.iter().flatten().filter(|(_, o)| o.teardrop_on.is_some()).map(|(body, _)| body.clone()).collect();
    expect.overhang = observed
        .overhang
        .values()
        .any(|o| o.unsupported_mm2 > 0.0 || o.up != [0.0, 0.0, 1.0] || o.threshold_deg.is_some())
        .then(|| {
            observed
                .overhang
                .iter()
                .map(|(body, o)| {
                    (
                        body.clone(),
                        OverhangExpect {
                            up: o.up,
                            threshold_deg: o.threshold_deg,
                            unsupported_mm2: round3(o.unsupported_mm2),
                            bed_mm2: round3(o.bed_mm2),
                            faces: o.faces,
                            bridges: o.bridges,
                            hanging_mm2: round3(o.hanging_mm2),
                            split_mm2: o.split_mm2.map(round3),
                            split_pieces: o.split_pieces,
                            split_joint_mm2: o.split_joint_mm2.map(round3),
                            teardrop_mm2: o.teardrop_mm2.map(round3),
                            teardrop_on: o
                                .teardrop_on
                                .as_ref()
                                .filter(|_| opted_on.contains(body))
                                .map(|on| on.iter().map(|(tag, mm2)| (tag.clone(), round3(*mm2))).collect()),
                            support_mm3: o.support_mm3.map(round3),
                        },
                    )
                })
                .collect()
        });
    expect.brief = observed.brief.clone();
    // Which motions the case says hold their clearance anywhere is the case's to say, not a measurement's.
    let anywhere: Vec<String> = expect.checks.iter().flat_map(|c| &c.motions).filter(|m| m.anywhere).map(|m| m.check.clone()).collect();
    expect.checks = observed.checks.as_ref().map(|c| ChecksExpect {
        passed: c.passed,
        failed: c
            .failed
            .iter()
            .map(|f| FailedCheckExpect {
                check: f.check.clone(),
                measured_mm: f.measured_mm.map(round3),
                measured_mm3: f.measured_mm3.map(round3),
                mismatch: f.mismatch.clone(),
            })
            .collect(),
        motions: c
            .motions
            .iter()
            .map(|m| MotionExpect {
                least_clearance_mm: m.least_clearance_mm.map(round3),
                certified_above_mm: m.certified_above_mm.map(round3),
                deepest_mm: m.deepest_mm.map(round3),
                at: m.at.map(round3),
                touches_from: m.touches_from.map(round3),
                anywhere: anywhere.contains(&m.check),
                ..m.clone()
            })
            .collect(),
    });
    expect.between_bodies = (!observed.between_bodies.is_empty()).then(|| {
        observed
            .between_bodies
            .iter()
            .map(|(pair, f)| {
                (
                    pair.clone(),
                    BetweenExpect {
                        verdict: f.verdict.clone(),
                        clearance_mm: f.clearance_mm.map(round3),
                        interference_mm3: round3(f.interference_mm3),
                        depth_mm: f.depth_mm.map(round3),
                        contact_mm2: f.contact_mm2.map(round3),
                        contact_patches: f.contact_patches,
                        gap_mm: f.gap_mm.map(round3),
                        press_fit: f.press_fit.as_ref().map(PressFitExpect::recorded),
                    },
                )
            })
            .collect()
    });
    // See `Expect::treatments`.
    if expect.treatments.is_some() || observed.treatments.iter().any(|t| t.mixed_corners.is_some()) {
        expect.treatments = Some(observed.treatments.clone());
    }
    // See `Expect::uneven_finish`.
    if expect.uneven_finish.is_some() || !observed.uneven_finish.is_empty() {
        expect.uneven_finish = Some(observed.uneven_finish.clone());
    }
    // See `Expect::unmirrored`.
    if expect.unmirrored.is_some() || !observed.unmirrored.is_empty() {
        expect.unmirrored = Some(observed.unmirrored.clone());
    }
    // See `Expect::anchors`.
    if expect.anchors.is_some() || !observed.anchors.is_empty() {
        expect.anchors = Some(observed.anchors.clone());
    }
    // See `Expect::holes`.
    if expect.holes.is_some() || !observed.holes.is_empty() {
        expect.holes = Some(observed.holes.clone());
    }
    // Only where the case already asks about tags. See `Expect::tags`.
    if expect.tags.is_some() {
        expect.tags = Some(
            observed
                .tags
                .iter()
                .map(|(t, b)| (t.clone(), b.map(round3)))
                .collect(),
        );
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::Suggestion;

    #[test]
    fn a_suggestion_is_read_from_the_refusal_and_written_where_the_refused_value_was() {
        let suggestion = Suggestion {
            after: "Largest radius measured to build on".into(),
            field: "blend".into(),
            refused: 2.0,
        };
        let message = "branches 4 ways at (0.0, 21.0, -0.0). Largest radius measured to build on this seam: 0.94 mm — rebuilt";
        assert_eq!(suggestion.value(message), Ok(0.94));
        assert!(suggestion.value("No radius built on this seam").is_err());

        let mut graph = serde_json::json!({ "nodes": [
            { "op": "union", "children": [0, 1], "blend": 2.0 },
            { "op": "union", "children": [2, 3], "blend": 0.0 },
        ]});
        assert_eq!(suggestion.apply(&mut graph, 0.94), 1);
        assert_eq!(graph["nodes"][0]["blend"], 0.94);
        assert_eq!(graph["nodes"][1]["blend"], 0.0);
    }
}
