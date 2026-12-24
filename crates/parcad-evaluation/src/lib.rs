//! What one evaluation of a part is: the snapshot every transport serialises,
//! and the mesh beside it for something to draw.
//!
//! Its own crate so that there is exactly one definition of it wherever a host
//! runs. `parcad-host` builds it from a worker's reply for the desktop window,
//! the browser and MCP, natively and, as ParCAD web, compiled to WebAssembly in
//! a tab (`crates/parcad-wasm-host`). Nothing may assemble a summary of its own
//! — see docs/ARCHITECTURE.md, "One application, two windows, and one with none".

use parcad_core::{
    graph::{Doc, Op},
    mesh::Tessellation,
};
use parcad_occt::protocol::LoosestGap;
use serde::Serialize;

/// Read an intent graph, naming the fix if it will not parse.
pub mod brief;
pub mod checks;
mod close_up;
pub mod form;
pub mod holes;
mod joints;
pub mod loosest;
pub mod openings;
mod symmetry;
pub mod press_fit;
pub mod print;
pub mod print_layout;
pub mod variants;

pub use brief::BriefReport;
pub use checks::{ChecksReport, FailedCheck};
pub use close_up::{CloseUp, SectionCut, REFERENCE_IN_CLOSE_UP};
pub use form::FormReport;
pub use holes::{HoleReport, SizedHole};
pub use joints::{JointFinding, JointsReport};
pub use loosest::loosest_fit;
pub use openings::OpeningsReport;
pub use symmetry::{SymmetryReport, UnmirroredPair};
pub use press_fit::{PressFitReport, PressRing};
pub use print::{PrintCheck, PrintFinding, Verdicts};

/// One value a script reported with `note(label, value)`.
#[derive(Debug, Clone, Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Note {
    pub label: String,
    /// A number, a string or a list of numbers, as the script gave it.
    pub value: serde_json::Value,
}

/// What a script reported with `note()`: requested values, never measured
/// ones, and said so in the reply itself so a model cannot read one as the
/// other. Capped in the script sandbox at 40 notes and 2000 characters;
/// `dropped` counts what the cap left out.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Notes {
    /// Always "from the script, not measured": what every value here is.
    pub source: &'static str,
    pub values: Vec<Note>,
    #[serde(skip_serializing_if = "is_zero")]
    pub dropped: usize,
}

/// A noted number to a millionth, so 4.4999999999999964 reads as the 4.5 it
/// was worked out to be.
fn legible(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(items) => items.into_iter().map(legible).collect(),
        serde_json::Value::Number(number) => match number.as_f64() {
            Some(v) if !number.is_i64() && !number.is_u64() => serde_json::json!((v * 1e6).round() / 1e6 + 0.0),
            _ => number.into(),
        },
        other => other,
    }
}

impl Notes {
    pub fn of(mut values: Vec<Note>, dropped: usize) -> Self {
        for note in &mut values {
            note.value = legible(note.value.take());
        }
        Self { source: "from the script, not measured", values, dropped }
    }
}

pub fn parse_graph(graph: serde_json::Value) -> Result<Doc, String> {
    parcad_core::envelope::parse_doc(graph)
}

/// The evaluation of a built part: measured, described and ready to draw.
///
/// `wall_ms` is what the build took as the caller saw it, and `reused` whether
/// it came from a build already made for the same graph.
pub fn evaluated(
    doc: &Doc,
    s: &parcad_occt::Success,
    wall_ms: u64,
    reused: bool,
) -> Result<Evaluated, String> {
    let (snapshot, bounds) = described(doc, s, wall_ms, reused)?;
    Ok(Evaluated {
        bounds,
        reference_bodies: s.reference_bodies().iter().map(|b| b.to_string()).collect(),
        snapshot,
        positions: s.positions.clone(),
        normals: s.normals.clone(),
        indices: s.indices.clone(),
        face_runs: s.face_runs.clone(),
        faces: s.faces.clone(),
        edges: s.edges.clone(),
        triangle_bodies: parcad_occt::drawing::TriangleOwners::of(s).bodies,
        body_names: s.bodies.iter().map(|body| body.name.clone()).collect(),
        measuring: Vec::new(),
    })
}

/// [`evaluated`]'s snapshot alone, for a caller that has drawn the mesh already.
pub fn snapshot(doc: &Doc, s: &parcad_occt::Success, wall_ms: u64, reused: bool) -> Result<EvaluationSnapshot, String> {
    Ok(described(doc, s, wall_ms, reused)?.0)
}

fn described(
    doc: &Doc,
    s: &parcad_occt::Success,
    wall_ms: u64,
    reused: bool,
) -> Result<(EvaluationSnapshot, parcad_core::measure::Aabb), String> {
    let (report, tess) = measure_brep(doc, s)?;
    let mut snapshot = describe(doc, &report, s, body_reports(s), tag_extents(doc, s), wall_ms);
    if snapshot.kind != "solid" && s.bodies.is_empty() {
        let c = match &s.mass {
            Some(exact) => exact.centroid,
            None => {
                let c = parcad_core::measure::area_centroid(&tess.vertices, &tess.triangles);
                [c.x, c.y, c.z]
            }
        };
        snapshot.centroid = round_point(c);
    }
    snapshot.reused_build = reused;
    snapshot.deviation_mm = s.deviation_mm.map(round_mm);
    if let Some(bound) = doc.stated_curve_bound() {
        // A bound rounds up, never down: 0.00004 mm must not read as 0.
        snapshot.curve_bound_mm = Some((bound.mm * 1e6).ceil() / 1e6);
        snapshot.curve_bound = Some(if bound.certified { "certified" } else { "estimated" });
    }
    snapshot.loft_wall_mm = s.loft_wall_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.facet_sag_mm = s.facet_sag_mm.map(round_mm);
    snapshot.thickened_mm = s.thickened_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.offset_mm = s.offset_mm.map(|w| WallRange { min: round_mm(w.min), max: round_mm(w.max) });
    snapshot.patch_gap_mm = s.patch_gap_mm.map(|d| (d * 1e6).ceil() / 1e6);
    // An error bound rounds up: a step of 1e-15 must not read as none.
    snapshot.curvature_jump_per_mm = s.curvature_jump_per_mm.map(|d| (d * 1e6).ceil() / 1e6);
    Ok((snapshot, report.bounds))
}

/// A part as binary STL — the welded triangles the viewport shows — and the
/// part it describes, measured as `evaluate_part` measures it; `deflection_mm`
/// is how far the file's triangles may stray from that.
pub fn stl(doc: &Doc, s: &parcad_occt::Success, reused: bool) -> Result<(Vec<u8>, ExportMeasured), String> {
    refuse_surfaces(s, "STL")?;
    let (report, tess) = measure_brep(doc, s)?;
    let mut bytes = Vec::new();
    tess.write_stl(&mut bytes)
        .map_err(|e| format!("writing STL: {e:#}"))?;
    let measured = ExportMeasured::of(&report, s, body_reports(s), Some(report.mesh.resolution_mm), reused);
    Ok((bytes, measured))
}

/// A mesh file describes closed solids, which a slicer fills; a surface has
/// no inside to fill.
fn refuse_surfaces(s: &parcad_occt::Success, format: &str) -> Result<(), String> {
    let surfaces: Vec<String> = if s.bodies.is_empty() {
        if s.kind.is_solid() { Vec::new() } else { vec!["the part".to_string()] }
    } else {
        s.bodies.iter().filter(|b| !b.kind.is_solid() && !b.reference).map(|b| format!("body `{}`", b.name)).collect()
    };
    if surfaces.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} is a surface, and {format} describes closed solids: a surface has no inside for a slicer to fill. Thicken it into a solid first — .thicken(t) — or export STEP, which carries surfaces exactly",
        surfaces.join(" and ")
    ))
}

/// A part as 3MF, measured as [`stl`] is: the same welded triangles as
/// [`stl`], with each named body its own object so a slicer can place it
/// apart, bodies in one `printedTogether` one object of several parts, each in
/// its body's colour. A one-solid part is one object called `name`.
pub fn three_mf(
    doc: &Doc,
    s: &parcad_occt::Success,
    reused: bool,
    name: &str,
    description: Option<&str>,
) -> Result<(Vec<u8>, ExportMeasured), String> {
    refuse_surfaces(s, "3MF")?;
    let (report, tess) = measure_brep(doc, s)?;
    let bodies = parcad_occt::body_meshes(s);
    let (reports, fits) = body_reports(s);
    let whole = ([report.bounds.min.x, report.bounds.min.y, report.bounds.min.z], [report.bounds.max.x, report.bounds.max.y, report.bounds.max.z]);
    let bed = doc.brief.as_ref().and_then(|brief| brief.bed());
    let layout = print_layout::lay(print_layout::pieces(doc, s, whole, &reports, &fits), bed);
    let mut objects = file_objects(doc, name, &tess, &bodies);
    for object in &mut objects {
        object.pose = layout.as_ref().and_then(|layout| layout.pose_of(object.parts[0].name));
    }
    let bytes = parcad_core::threemf::write_3mf(&objects, description).map_err(|e| format!("writing 3MF: {e:#}"))?;
    let mut measured = ExportMeasured::of(&report, s, (reports, fits), Some(report.mesh.resolution_mm), reused);
    measured.laid = layout.and_then(|layout| layout.told()).unwrap_or_default();
    measured.printed_apart = printed_apart(doc, &measured.between_bodies);
    Ok((bytes, measured))
}

/// The 3MF's objects: each body alone, or gathered under the object its
/// `printedTogether` names, in the order the script returned them.
fn file_objects<'a>(
    doc: &'a Doc,
    name: &'a str,
    whole: &'a Tessellation,
    bodies: &'a [(String, Tessellation)],
) -> Vec<parcad_core::threemf::Object<'a>> {
    use parcad_core::threemf::{Object, Part};
    let declared = doc.bodies().unwrap_or_default();
    let materials = doc.body_materials();
    let color_of = |body: &str| {
        let at = declared.iter().position(|b| b.name == body)?;
        materials.get(at).copied().flatten().and_then(|m| m.rgb())
    };
    if bodies.is_empty() {
        return vec![Object { name, parts: vec![Part { name, mesh: whole, color: materials.first().copied().flatten().and_then(|m| m.rgb()) }], pose: None }];
    }
    let mut objects: Vec<Object<'a>> = Vec::new();
    for (body, mesh) in bodies {
        let together = declared.iter().find(|b| b.name == *body).and_then(|b| b.printed_together.as_deref());
        let part = Part { name: body.as_str(), mesh, color: color_of(body) };
        match together {
            Some(object) => match objects.iter_mut().find(|o| o.name == object) {
                Some(existing) => existing.parts.push(part),
                None => objects.push(Object { name: object, parts: vec![part], pose: None }),
            },
            None => objects.push(Object { name: body.as_str(), parts: vec![part], pose: None }),
        }
    }
    objects
}

/// Geometry in the layout three.js wants, plus the description of what it is.
///
/// Everything measurable lives in `snapshot` and nowhere else. The mesh arrays
/// beside it are for something to *draw*; they are not a second account of the
/// part, and no caller may assemble one from them.
#[derive(Serialize)]
pub struct Evaluated {
    /// Vertex positions, flattened xyz.
    pub positions: Vec<f32>,
    /// Surface normals, flattened xyz.
    pub normals: Vec<f32>,
    /// Triangle indices.
    pub indices: Vec<u32>,
    /// Logical edge curves, each a polyline.
    pub edges: Vec<parcad_occt::EdgeCurve>,
    /// Where each face's triangles sit in `indices`, and which face each run is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub face_runs: Vec<parcad_occt::protocol::FaceRun>,
    /// What each face is: kind, area, centroid, direction, neighbours and
    /// tags. Kept beside the triangles rather than in the snapshot because it
    /// is as long as the part has faces, and the snapshot is the thing a
    /// caller reads.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<parcad_occt::protocol::FaceSummary>,
    /// What the part is — the one artifact every transport serialises.
    pub snapshot: EvaluationSnapshot,
    /// The measured bounds, unrounded, for the renderer to frame with: the
    /// part's own, a reference body left out, so a 300 mm wall drawn beside
    /// a 36 mm bracket cannot shrink the bracket to a few pixels.
    ///
    /// Not serialised: [`EvaluationSnapshot`] already states the bounds for
    /// anyone reading the reply, to the micron every other length is reported
    /// at. This copy exists because framing is arithmetic rather than reporting,
    /// and rounding a camera's input is a different decision from rounding a
    /// measurement.
    #[serde(skip)]
    pub bounds: parcad_core::measure::Aabb,
    /// Which named body each triangle belongs to, numbered as `body_names`
    /// lists them; empty for one solid. A section decides what is material
    /// body by body.
    #[serde(skip)]
    pub triangle_bodies: Vec<u32>,
    /// The named bodies in the order `triangle_bodies` numbers them — the
    /// script's. Empty for one solid.
    #[serde(skip)]
    pub body_names: Vec<String>,
    /// The reference bodies' names: drawn in the reference colour whether or
    /// not a view asked for materials.
    #[serde(skip)]
    pub reference_bodies: Vec<String>,
    /// What the snapshot does not say yet, for a window that draws the part
    /// first and measures the rest after; empty when it is whole.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub measuring: Vec<Pending>,
}

/// A part of the snapshot still being measured, named by the field it fills.
#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    /// `volume_mm3`, `between_bodies`, `checks` or `print_check`.
    pub field: &'static str,
    /// For `between_bodies`, the body pairs measured so far, of `of`; for
    /// `checks`, the motion pairs swept so far, when motions are what they wait on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<usize>,
    /// For `checks`: the seconds of a request that finished no motion pair,
    /// so the next one finishes a pair only with more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_more_than_s: Option<u64>,
}

impl Pending {
    pub fn pairs(done: usize, of: usize) -> Self {
        Self { field: "between_bodies", done: Some(done), of: Some(of), needs_more_than_s: None }
    }

    /// The bodies' exact volume, area and centroid, with what is judged on
    /// them: the brief and the tag extents.
    pub fn volume() -> Self {
        Self { field: "volume_mm3", done: None, of: None, needs_more_than_s: None }
    }

    pub fn checks() -> Self {
        Self { field: "checks", done: None, of: None, needs_more_than_s: None }
    }

    /// The checks, waiting on the motion pairs a request of `seconds` left.
    pub fn motion_pairs(left: parcad_occt::protocol::MotionsLeft, seconds: u64) -> Self {
        Self { field: "checks", done: Some(left.swept), of: Some(left.of), needs_more_than_s: left.stalled.then_some(seconds) }
    }

    pub fn print_check() -> Self {
        Self { field: "print_check", done: None, of: None, needs_more_than_s: None }
    }
}

/// Read access for callers that list entities rather than serialise geometry.
///
/// The fields are public only because `parcad-host`'s renderer, a crate away,
/// draws the mesh. They once had four getters, one per value the MCP server
/// wanted, and that is how a transport ends up assembling its own idea of what
/// an evaluation is. Read measurements from the [`EvaluationSnapshot`] — there
/// is one of those, and every transport serialises the same one.
impl Evaluated {
    pub fn edges(&self) -> &[parcad_occt::EdgeCurve] {
        &self.edges
    }
}

/// A millimetre value, rounded to the micron for the reply.
///
/// **This drops noise, not measurement.** The field is evaluated in f32, and an
/// f32 widened to f64 no longer has a short decimal form: 30.15 comes back out
/// as `30.149999618530273`, because `serde_json` must print every digit needed
/// to round-trip the f64 it was handed. Those fourteen trailing digits are the
/// f32's own rounding error, serialised as though it were measurement, at a
/// precision three orders of magnitude past anything the pipeline resolves.
/// "Report measured values" cuts against that as much as it cuts against
/// reporting a requested one.
///
/// (An f32 field needs none of this — serde prints it as the shortest decimal
/// that round-trips *as f32*, which is "30.15". Only the widened ones do.)
///
/// It is also the difference between a centroid of `0` and one of
/// `6.066550368146516e-7`, which a reader takes for a real offset. Rounding is
/// the only thing that turns that back into zero.
///
/// A micron is far below any tolerance a millimetre part carries and below what
/// the sampling grids resolve, so nothing a caller could act on is lost. The
/// `+ 0.0` is not decoration: without it a value just under zero rounds to
/// `-0.0` and serialises with the sign still attached.
///
/// Everything a transport serialises goes through here. Measurements keep full
/// precision inside the kernel, where they are compared and accumulated; this
/// is a decision about the *reply*, in the same module that chose `medium` over
/// `inside` for the same kind of reason.
/// A measured range, in mm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct WallRange {
    pub min: f64,
    pub max: f64,
}

/// A surface, measured: `open` while it has free edges, which is what
/// `.thicken(t)` or a stitch with patches changes.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SurfaceSummary {
    /// The surface bodies' area, off the mesh.
    pub area_mm2: f64,
    pub open: bool,
    pub faces: usize,
    /// Connected sheets of faces.
    pub shells: usize,
    /// Edges bordered by one face: where the surface ends. Select them with
    /// `{ role: "boundary" }`.
    pub free_edges: usize,
    pub free_edge_length_mm: f64,
    /// Free edges joined into closed loops (a tube's two rims are two) and
    /// into chains that do not close (a sheet's outline is one loop).
    pub boundary_loops: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub open_chains: usize,
    /// What a surface is not, and what to do about it.
    pub note: &'static str,
}

const SURFACE_NOTE: &str = "a surface has no volume, wall or print bed: .thicken(t) makes it a solid, \
     stitchSurfaces(...) closes it into one when its free edges meet; STEP export carries it as it is";

impl SurfaceSummary {
    fn of(measures: &[&parcad_occt::SurfaceMeasure], area_mm2: f64) -> Self {
        let free_edges = measures.iter().map(|m| m.free_edges).sum();
        Self {
            area_mm2: round_mm(area_mm2),
            open: free_edges > 0,
            faces: measures.iter().map(|m| m.faces).sum(),
            shells: measures.iter().map(|m| m.shells).sum(),
            free_edges,
            free_edge_length_mm: round_mm(measures.iter().map(|m| m.free_edge_length_mm).sum()),
            boundary_loops: measures.iter().map(|m| m.boundary_loops).sum(),
            open_chains: measures.iter().map(|m| m.open_chains).sum(),
            note: SURFACE_NOTE,
        }
    }
}

/// Why a reply's volume, area and centroid are the mesh's, when they are.
const MESH_MASS_NOTE: &str = "volume, area and centroid are the mesh's, within resolution_mm of the surface: \
    OpenCASCADE's integrals cannot be trusted on this part — an offset or extruded-curve face, or a \
    spline wall whose integral disagreed with its mesh — and have read such parts up to 72 % wrong";

/// Whether a reply's part is solid, surface or mixed.
fn part_kind(s: &parcad_occt::Success) -> &'static str {
    if s.bodies.is_empty() {
        return if s.kind.is_solid() { "solid" } else { "surface" };
    }
    let own = s.bodies.iter().filter(|b| !b.reference).count();
    let solids = s.bodies.iter().filter(|b| !b.reference && b.kind.is_solid()).count();
    if solids == own {
        "solid"
    } else if solids == 0 {
        "surface"
    } else {
        "mixed"
    }
}

pub fn round_mm(v: f64) -> f64 {
    round_to(v, 1e3)
}

fn round_to(v: f64, scale: f64) -> f64 {
    (v * scale).round() / scale + 0.0
}

/// The same, for a point.
pub fn round_point(p: [f64; 3]) -> [f64; 3] {
    [round_mm(p[0]), round_mm(p[1]), round_mm(p[2])]
}

/// A direction cosine, which needs finer rounding than a length.
///
/// These are unit vectors, so a micron of rounding is a thousandth of the whole
/// range — coarse enough to be visible as a skewed axis. A millionth is not,
/// and is still a third of the digits.
pub fn round_dir(d: [f64; 3]) -> [f64; 3] {
    d.map(|v| round_to(v, 1e6))
}

/// For a count that is only worth saying when there is one.
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A share of something, 0 to 1. A hundredth of a percent is finer than any
/// pixel count these are computed from.
pub fn round_fraction(v: f64) -> f64 {
    round_to(v, 1e4)
}

/// One evaluation, in measured values: the artifact a caller reasons about.
///
/// **There is one of these and every transport serialises it.** MCP returns it
/// as the reply to `evaluate_part`; the two windows receive it as the `snapshot`
/// field of an [`Evaluated`], beside the mesh they draw. None of the three is
/// allowed to compute, re-derive or re-scan any of it, because a summary is a
/// statement about the model, and a statement that exists on one transport and
/// not another is the divergence this module was extracted to stop. The MCP
/// server once built its own copy from the raw graph JSON, which is how it came
/// to look for `smooth` and `squircle` nodes — DSL method names that have never
/// been ops; the editor once assembled its own from a raw `PartReport`, which is
/// how the window and an agent came to disagree about how many nodes a script
/// was using.
///
/// Separate from [`Evaluated`] because the two answer different questions.
/// `Evaluated` carries a mesh for something to *draw*; this carries what the
/// part *is*, for a caller that cannot look at the screen. Both come from one
/// evaluation, so they cannot describe different parts.
///
/// Every field is measured from what the kernel produced, except `treatments`
/// and `unused_nodes`, which are read off the document because a requested
/// treatment that resolved to no edges, and a shape the root never reaches, are
/// exactly what a caller needs to be told about.
#[derive(Serialize, schemars::JsonSchema)]
pub struct EvaluationSnapshot {
    /// The verdicts, first, so they are the first thing read: the part's
    /// own `checks`, judged on this build — `passed` with the count, or
    /// `failed` with each failing check named, measured and located — and
    /// `print_check`, whether the part prints. `checks` is absent when the
    /// script carries none, `print_check` for a surface; the one that fails
    /// comes first (see [`Verdicts`]).
    #[serde(flatten)]
    pub verdicts: Verdicts,
    /// Always "mm".
    pub units: String,
    /// `solid` — every body encloses a volume; `surface` — faces with no
    /// inside, as a surface loft or trim leaves them, which have no volume,
    /// watertightness or print bed and report `surface` instead; `mixed` — a
    /// part in named bodies, some of each.
    pub kind: &'static str,
    /// Taken from the geometry, never from the requested framing.
    pub size: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    /// The enclosed volume; for a mixed part, its solid bodies'. Absent for
    /// a surface, which encloses none. Integrated over the exact surfaces,
    /// unless `volume_note` says otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    pub area_mm2: f64,
    /// The centre of the volume, or of a surface's area.
    pub centroid: [f64; 3],
    /// Present when the three figures above are the mesh's: the part has a
    /// face OpenCASCADE's integrals have read wrong, so the mesh, which sits
    /// within `resolution_mm` of the surface, is the better number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_note: Option<&'static str>,
    /// What is true of a surface: its area, its free edges and whether it
    /// closes. Present when any body is a surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceSummary>,
    /// The kernel's own counts. Optional on the wire for the readers written
    /// when a field-sampled evaluation had none; every reply now carries them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faces: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topological_edges: Option<usize>,
    pub triangles: usize,
    /// What the mesher achieved, never what was asked for.
    pub resolution_mm: f64,
    /// For a part with a `{ fit }` section entry: the furthest any point it
    /// was fitted through sits from the curve the part was built with, in
    /// mm, the worst over every fit — and for a `{ curve }` entry, the
    /// furthest any of its check points (points of the function between the
    /// ones the curve was built through) sits from it. Measured on the built
    /// curve, never the tolerance asked for. Absent when there are neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deviation_mm: Option<f64>,
    /// For a part with a section curve drawn from a function
    /// (`{ curve: t => [x, y] }`): the most any such curve may be from its
    /// function, in mm, rounded up. Computed by the script where the function
    /// lives — the kernel cannot run it — and checked by the kernel, whose
    /// measurement against points of the function is `deviation_mm`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve_bound_mm: Option<f64>,
    /// `certified` when every such bound is proven from the function's own
    /// fourth-derivative bound, `estimated` when any was read off samples.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve_bound: Option<&'static str>,
    /// For a part with a `loft(..., { wall })`: the thinnest and thickest
    /// that wall measures between its two skins, square to the outside, in
    /// mm. Measured, never the thickness asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loft_wall_mm: Option<WallRange>,
    /// For a part with a ruled loft: the furthest its walls lie from the
    /// smooth loft through the same sections, in mm — how flat the facets
    /// between sections are, which a render shows as banding (0.14 mm was
    /// faintly visible at 768 px on a 180 mm shade). Measured both ways
    /// between the two surfaces; absent when nothing is ruled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facet_sag_mm: Option<f64>,
    /// For a part with `.thicken(t)`: the thinnest and thickest the solid
    /// measures through, square to the surface it was made from, at a grid of
    /// points on every face. Measured, never the thickness asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickened_mm: Option<WallRange>,
    /// For a part with `.offsetSurface(d)`: how far the offset surface
    /// measures from its surface, least and greatest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<WallRange>,
    /// For a part with a filled (non-flat) `patch()`: the widest its boundary
    /// strays from the edges it fills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch_gap_mm: Option<f64>,
    /// For a part with a `smooth()`: the largest step in normal curvature where
    /// a blend meets the faces it joins, per mm, rounded up to 1e-6. 0 is
    /// curvature continuous; a `fillet()` of radius R would step by 1/R.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curvature_jump_per_mm: Option<f64>,
    /// Whether the solid bodies' mesh closes; absent for a surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watertight: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_manifold_edges: Option<usize>,
    /// Connected pieces of surface, measured over the whole part: one for a
    /// part, more for pieces drawn together. Watertight and the right volume
    /// both hold for five bars. For a part that returns several named bodies
    /// this should equal `named_bodies.len()`; each entry's own `pieces`
    /// says whether that body is in one piece.
    #[serde(default = "one_body")]
    pub bodies: usize,
    /// Closed surfaces inside another: a shell's cavity. Not a defect by
    /// itself, which is why it is counted apart from `bodies`.
    #[serde(default)]
    pub voids: usize,
    /// Each named body of a part that returns several, measured on its own
    /// with the same code that measured the whole. Empty for a one-solid part.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named_bodies: Vec<BodyReport>,
    /// How every pair of named bodies sits, measured on the exact solids the
    /// way `check_fit` measures a part against a reference: `interfering`
    /// with a shared volume is a clip drawn through the body it clips onto;
    /// `clear` by a clearance is the fit the design asked for. Empty unless
    /// the exact kernel measured at least two bodies.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub between_bodies: Vec<BodyFit>,
    /// How the bodies move together on one drive, when the script declares a
    /// `mechanism`: each joint's axis, parent and knots, resolved, for a
    /// viewer to play whether or not a check reads it. Drawn, not certified,
    /// until a `moves` or `pushes` check under `checks.mechanism` says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mechanism: Option<checks::MechanismPath>,
    /// What the part stands on: the surface in its lowest plane and the number
    /// of separate patches it is in. A printed part rests on that face, and
    /// eighteen small patches where one slab was meant is the underside defect
    /// no other number here shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stands_on: Option<StandsOn>,
    /// Which printer beds take the part, each printed piece by itself and the
    /// way up it prints, and by how much the others miss: the piece, and its
    /// size against the bed on the axis that fails. A piece that fits no bed is
    /// one to split, and this says so before a slicer does.
    /// Empty for a part with a surface body, which has nothing to print.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub prints_on: Vec<PrintsOn>,
    /// How the part stands on the bed, for a window to draw. Poses say
    /// nothing to a model, so no tool reply carries it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub print_layout: Option<print_layout::PrintLayout>,
    /// Names available to selectors, each once; `tag_extents` says where
    /// each one is and how many nodes wrote it.
    pub tags: Vec<String>,
    /// Where each of those tags actually is: the exact bounds of the faces the
    /// kernel's lineage says the tag still owns on the finished part.
    ///
    /// The overall `bounds_min` / `bounds_max` / `centroid` above say where the
    /// *part* is, which a symmetric part answers with zeros however wrong it is.
    /// These say where each named feature is inside it, and that is the number
    /// that catches a feature built facing the wrong way, sitting on the wrong
    /// side of centre, or scaled to something other than what was intended —
    /// the class of error every other check in this reply passes. See
    /// docs/PERCEPTION.md §3.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tag_extents: Vec<TagExtent>,
    /// Tags no face of the finished part carries: nothing that node made
    /// survived to the surface, or the name is spelled differently. Worth
    /// acting on — a shape that was unioned in and then entirely cut away is
    /// usually not what was meant.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlocated_tags: Vec<String>,
    /// Each frame the script names on its shapes (`shape.anchor(name, frame)`),
    /// measured on the built part: where its origin is, which way its z
    /// points, and `off_surface_mm`, its origin's distance from the body's
    /// surface. A frame declared on a face reads 0; one a mouth or a hole
    /// was meant to be on and is not reads the miss.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<AnchorReport>,
    /// Anchors left unmeasured past the first 12 a body names, in the order
    /// written: each costs a classification and a distance on the built body.
    #[serde(skip_serializing_if = "is_zero")]
    pub anchors_unmeasured: usize,
    /// Set by the caller that ran the script, which alone knows them
    /// ([`holes::hole_reports`]), as `notes` is.
    ///
    /// Each kind of hole the script's hole helpers sized ("M2 self-tap"):
    /// how many a cut made, their diameter read off their walls, and that
    /// diameter taken apart into the standard's and what the printer's
    /// calibration added, with where each came from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<HoleReport>,
    /// What to do about the holes' calibration: ask the user for it when a
    /// hole is drawn at the standard's size, and what a slicer's hole
    /// compensation does to one that is calibrated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holes_note: Option<String>,
    /// Every opening the kernel measured, for `holes: { across }` checks and
    /// [`EvaluationSnapshot::with_sized_holes`]; the reply carries the ones
    /// nothing reads, as `Verdicts::openings`.
    #[serde(skip)]
    pub openings: Vec<parcad_occt::protocol::OpeningMeasure>,
    /// The widest gap in each hole a checked body stands in, for the same.
    #[serde(skip)]
    pub loosest: Vec<LoosestGap>,
    /// Every cut that took material from a named feature besides the one
    /// it was for — "grille cuts boss" — measured on the exact solids as the
    /// cut was made, with the volume it took and where. Empty is the common
    /// case and is left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collisions: Vec<Collision>,
    /// How many distinct materials the part's bodies wear, from `.material()`.
    /// Views are drawn in neutral grey regardless; pass `materials: true` to
    /// see them.
    #[serde(skip_serializing_if = "is_zero")]
    pub materials: usize,
    /// Bodies that touch, wear different colours and are each an object of
    /// their own, which a slicer lays on the bed apart: the sentence naming
    /// them and `printedTogether`. Absent when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printed_apart: Option<String>,
    /// Edge treatments the finished part actually depends on.
    pub treatments: Vec<Treatment>,
    /// Where a body's edge finish is not carried through: one of a set of
    /// like edges left sharp where the others are treated, or a blend that
    /// stops partway along an edge. Read off the finished solid, on the
    /// outside only: an edge running along another body is a seam and is not
    /// listed. Absent when there is none. See docs/PERCEPTION.md §27.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uneven_finish: Vec<FinishFinding>,
    /// Nodes the root does not reach: shapes the script built and never used.
    /// Absent when there are none. Not an error — a part still evaluates — but
    /// it is almost always a line that was meant to be cut with or unioned in.
    #[serde(skip_serializing_if = "is_zero")]
    pub unused_nodes: usize,
    /// What the script reported with `note()`: values it computed or asked
    /// for, never measured on the built part, and labelled so. Absent when
    /// the script noted nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Notes>,
    /// Which kernel produced this: `brep`, the only one. Kept on the wire
    /// because readers ask for it by name — `eval/field/which-backend-measured`
    /// is the regression for a field the instructions name and the reply lacks.
    pub backend: String,
    pub kernel_ms: u64,
    /// True when this came from a build already made for the same graph — by
    /// an earlier evaluate, export or window — rather than a new one.
    /// `kernel_ms` is then what that build took.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reused_build: bool,
    /// Images rendered alongside these measurements, in the order they were
    /// asked for. The pixels ride with the reply; this says what each one shows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<RenderedView>,
}

fn one_body() -> usize {
    1
}

/// A frame the script named on a shape, where the built part has it.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct AnchorReport {
    pub name: String,
    /// The named body it is on and was measured against; absent for a part in one shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub origin: [f64; 3],
    pub z: [f64; 3],
    /// How far the origin is from the body's surface, never negative: 0 on it.
    pub off_surface_mm: f64,
    /// Which side of the surface the origin is on when it is off it: `air`,
    /// or `material` for one buried inside the body.
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub side: Option<&'static str>,
    /// For an origin on the surface, which way z goes: `out of the body`,
    /// as an anchor's z should, or `into the body`, a frame turned over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub z_points: Option<&'static str>,
}

impl AnchorReport {
    pub fn of(a: &parcad_occt::AnchorMeasured) -> Self {
        let off = round_mm(a.signed_mm.abs());
        Self {
            name: a.name.clone(),
            body: a.body.clone(),
            origin: round_point(a.origin),
            z: round_point(a.z),
            off_surface_mm: off,
            side: (off > 0.0).then_some(if a.signed_mm < 0.0 { "material" } else { "air" }),
            z_points: a.z_out.map(|out| if out { "out of the body" } else { "into the body" }),
        }
    }
}

/// One named body of a part that returns several, measured alone.
///
/// The same measurements the part-level snapshot carries, off this body's
/// own slice of the mesh: `parcad_occt::measure_bodies` cuts the slice and
/// runs the whole-part code on it, so a body's volume and the part's are the
/// same kind of number and the bodies' volumes sum to the part's.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct BodyReport {
    pub name: String,
    /// `solid` or `surface`.
    pub kind: &'static str,
    /// True for a reference body (`.reference()`): measured here and against
    /// every other body in `between_bodies`, drawn in the reference colour,
    /// and in no file and no whole-part number — not `bodies`, `volume_mm3`,
    /// `size` or `stands_on`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    /// How the body is made when it is not printed (`.made()`), as
    /// "sheet, 18 mm poplar plywood": the print check holds it to that
    /// process instead of to a printer's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    /// What the body is when it is bought (`.bought()`): in fit and
    /// interference checks like any body, never judged as a print.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bought: Option<String>,
    pub size: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    /// Absent for a surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    pub area_mm2: f64,
    /// The centre of the volume, or of a surface's area.
    pub centroid: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceSummary>,
    pub faces: usize,
    pub topological_edges: usize,
    pub triangles: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watertight: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_manifold_edges: Option<usize>,
    /// Free-standing pieces inside this one named body: one when it is
    /// intact. Two is the accidental split — a body whose own booleans left
    /// it in parts — which the part-level `bodies` count cannot tell from a
    /// second body that was meant.
    pub pieces: usize,
    pub voids: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stands_on: Option<StandsOn>,
}

impl BodyReport {
    fn of(b: &parcad_occt::MeasuredBody, surface: Option<&parcad_occt::SurfaceMeasure>) -> Self {
        let size = b.bounds.size();
        let solid = b.kind.is_solid();
        let centroid = if solid { b.mass.centroid } else { b.area_centroid };
        Self {
            name: b.name.clone(),
            kind: if solid { "solid" } else { "surface" },
            reference: b.reference,
            made: None,
            bought: None,
            size: round_point([size.x, size.y, size.z]),
            bounds_min: round_point([b.bounds.min.x, b.bounds.min.y, b.bounds.min.z]),
            bounds_max: round_point([b.bounds.max.x, b.bounds.max.y, b.bounds.max.z]),
            volume_mm3: solid.then(|| round_mm(b.mass.volume_mm3)),
            area_mm2: round_mm(b.mass.area_mm2),
            centroid: round_point([centroid.x, centroid.y, centroid.z]),
            surface: surface.map(|m| SurfaceSummary::of(&[m], b.mass.area_mm2)),
            faces: b.faces,
            topological_edges: b.edges,
            triangles: b.stats.triangles,
            watertight: solid.then_some(b.stats.watertight),
            non_manifold_edges: solid.then_some(b.stats.non_manifold_edges),
            pieces: b.stats.bodies,
            voids: b.stats.voids,
            stands_on: if solid { b.stands_on.as_ref().map(StandsOn::from) } else { None },
        }
    }
}

/// Two named bodies and how they sit against each other, on the exact solids.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct BodyFit {
    pub a: String,
    pub b: String,
    /// `clear`, `touching` or `interfering`.
    pub verdict: String,
    /// Volume the two share, mm³; zero unless they interfere.
    pub interference_mm3: f64,
    /// Least distance between them when they do not overlap; absent when
    /// they interfere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    /// A point on `a`, then one on `b`, where that clearance is measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closest_mm: Option<[[f64; 3]; 2]>,
    /// How far one reaches into the other, mm: the thickest the shared
    /// material gets, and so what has to move for them to part. Present only
    /// when they interfere, and the number to read there — a shared volume is
    /// not a depth, and 0.002 mm³ along a rim is a graze of two microns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// Where that depth is attained.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<[f64; 3]>,
    /// The surface the two share, mm². Present only when they touch, and the
    /// number to read there: `touching` says the same for a face seated over
    /// 2800 mm² and for two corners that graze at 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_mm2: Option<f64>,
    /// How many separate patches that contact is in: one seated face is 1,
    /// a lid resting on two bosses is 2, a point or an edge is 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_patches: Option<usize>,
    /// Its area-weighted centre — a seat's is near the middle of the face,
    /// a corner graze's is at the corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_center_mm: Option<[f64; 3]>,
    /// The nearest the two come where they do not touch, mm: between faces
    /// that look at each other across open space, such as a lid's lip and
    /// the wall it drops inside. Present only when they touch and such faces
    /// exist, and the number that says how loosely one sits in the other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// A point on `a`, then one on `b`, that gap is between.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_at_mm: Option<[[f64; 3]; 2]>,
    /// Where a `clear` or `touching` check names the pair and one stands in a
    /// hole of the other: the widest the gap round it is, mm, over most of the
    /// length it reaches in. Beside a small clearance, a large one says the
    /// hole is not the shape of what stands in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loosest_mm: Option<f64>,
    /// A point on the hole's wall, then the nearest of what stands in it:
    /// where a failed check says it was measured.
    #[serde(skip)]
    #[schemars(skip)]
    pub loosest_at_mm: Option<[[f64; 3]; 2]>,
    /// The kernel could not cut one of their holes, so its gap is not known.
    #[serde(skip)]
    pub is_uncut: bool,
    /// In place of `clearance_mm` for a pair farther apart than the nearest
    /// ones, which alone are measured exactly: certainly clear, by at least
    /// this much. `bodies: [a, b]` measures it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearance_at_least_mm: Option<f64>,
    /// The seat a round body sunk into the other's bore makes, which only
    /// [`PressFitReport`] reads and says.
    #[serde(skip)]
    #[schemars(skip)]
    pub press_fit: Option<parcad_occt::PressFit>,
}

/// How many of the nearest clear pairs a snapshot measures exactly, of the
/// part's pairs and of its references' among themselves: the 16 a reply
/// lists and the first it leaves out, whose clearance is the least of the
/// rest. Every pair that could touch or interfere is measured too.
pub const NEAREST_PAIRS: usize = 17;

/// Which body pairs a build of `doc` measures exactly: the nearest
/// [`NEAREST_PAIRS`], the ones its checks read, and the nearest of each of
/// `bodies`, which a reply that names them lists. Every other pair is
/// bounded, and certainly clear.
pub fn pairs_exactly(doc: &Doc, bodies: &[String]) -> parcad_occt::Exactly {
    parcad_occt::Exactly {
        nearest: NEAREST_PAIRS,
        bodies: bodies.to_vec(),
        pairs: doc.checks.iter().filter_map(|check| check.pair().cloned()).collect(),
    }
}

impl From<&parcad_occt::BodyFit> for BodyFit {
    fn from(f: &parcad_occt::BodyFit) -> Self {
        Self {
            a: f.a.clone(),
            b: f.b.clone(),
            verdict: f.verdict.clone(),
            interference_mm3: round_mm(f.interference_mm3),
            clearance_mm: f.clearance_mm.map(round_mm),
            closest_mm: f.closest_mm.map(|[a, b]| [round_point(a), round_point(b)]),
            depth_mm: f.depth_mm.map(round_mm),
            deepest_mm: f.deepest_mm.map(round_point),
            contact_mm2: f.contact_mm2.map(round_mm),
            contact_patches: f.contact_patches,
            contact_center_mm: f.contact_center_mm.map(round_point),
            gap_mm: f.gap_mm.map(round_mm),
            gap_at_mm: f.gap_at_mm.map(|[a, b]| [round_point(a), round_point(b)]),
            loosest_mm: None,
            loosest_at_mm: None,
            is_uncut: false,
            // Down, so the figure stays a lower bound.
            clearance_at_least_mm: f.clearance_at_least_mm.map(|mm| (mm * 1e3).floor() / 1e3),
            press_fit: f.press_fit.clone(),
        }
    }
}

/// One cut that took material from a named feature besides the one it was
/// for — `parcad_occt::protocol::Collision`, rounded for the reply.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Collision {
    /// The cut, by its tool's tag (`grille`), its own, or its tool's kind and node.
    pub cut: String,
    /// The feature the cut took the most material from: what it was for.
    pub target: String,
    /// The feature it also cut into.
    pub feature: String,
    /// How much it took from `feature`, mm³. Any amount is reported: a
    /// grille 0.3 mm into a screw boss is a defect at 0.05 mm³.
    pub removed_mm3: f64,
    /// The centre and size of the box the removed material spans.
    pub at: [f64; 3],
    pub extent_mm: [f64; 3],
    /// The named body the cut is in, for a part in several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

impl From<&parcad_occt::protocol::Collision> for Collision {
    fn from(c: &parcad_occt::protocol::Collision) -> Self {
        Self {
            cut: c.cut.clone(),
            target: c.target.clone(),
            feature: c.feature.clone(),
            removed_mm3: round_mm(c.removed_mm3),
            at: round_point(c.at),
            extent_mm: round_point(c.extent_mm),
            body: c.body.clone(),
        }
    }
}

/// What the exact kernel measured per body and between bodies, for the
/// snapshot and for an export's `measured`. The pairs are all of them or none:
/// a build that held some back lists them once the rest are measured.
pub fn body_reports(s: &parcad_occt::Success) -> (Vec<BodyReport>, Vec<BodyFit>) {
    (
        parcad_occt::measure_bodies(s)
            .iter()
            .map(|b| BodyReport::of(b, s.surfaces.iter().find(|m| m.body.as_deref() == Some(b.name.as_str()))))
            .collect(),
        if s.pairs_left == 0 { s.between.iter().map(|fit| BodyFit::from(fit).with_loosest(&s.loosest)).collect() } else { Vec::new() },
    )
}

/// `parcad_core::mesh::BedContact`, carried here with the schema the MCP
/// tool needs, rounded like every other number in the snapshot.
/// One printer bed against the part's size, from `measure::fits_beds`: lying
/// flat as drawn or turned a quarter turn, never tipped, so a diagonal
/// placement that would fit is reported as not fitting.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PrintsOn {
    pub bed: String,
    pub fits: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lying: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_by: Option<String>,
}

impl From<parcad_core::measure::BedFit> for PrintsOn {
    fn from(fit: parcad_core::measure::BedFit) -> Self {
        Self {
            bed: fit.bed,
            fits: fit.fits,
            lying: fit.lying.map(str::to_string),
            over_by: fit.over_by,
        }
    }
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct StandsOn {
    /// Height of the lowest plane, in mm.
    pub z_mm: f64,
    /// Surface lying flat in that plane, in mm².
    pub area_mm2: f64,
    /// Separate regions of it: one for a slab, one per foot, many for stubs.
    pub patches: usize,
    /// `area_mm2` over the bounding footprint: a slab near 1, stubs near 0.
    pub footprint_fraction: f64,
    /// How far above the plane a vertex may sit and still count, in mm.
    pub tolerance_mm: f64,
}

impl From<&parcad_core::mesh::BedContact> for StandsOn {
    fn from(c: &parcad_core::mesh::BedContact) -> Self {
        Self {
            z_mm: round_mm(c.z_mm),
            area_mm2: round_mm(c.area_mm2),
            patches: c.patches,
            footprint_fraction: (c.footprint_fraction * 1000.0).round() / 1000.0,
            tolerance_mm: round_mm(c.tolerance_mm),
        }
    }
}

impl EvaluationSnapshot {
    /// Record what was drawn alongside these measurements.
    ///
    /// Takes the summaries a transport has already split from their pixels, so
    /// that saying what an image shows and carrying the image are separate
    /// decisions.
    pub fn with_views(mut self, views: Vec<RenderedView>) -> Self {
        // Poses are for a window to draw; `prints_on` says to a model what they mean.
        self.print_layout = None;
        if !views.is_empty() {
            self.views = views;
        }
        self
    }
}

/// One tag's own bounding box, and the middle of it.
///
/// A restatement of `parcad_occt::TagBounds` plus the two fields a reader
/// would otherwise have to subtract for itself: `size` and `center` are what
/// the question *is this feature where I think it is* is actually asked in,
/// and `PartReport` exists so nothing has to ask a follow-up.
///
/// `center` is the middle of the box and not a centre of mass: the box is the
/// tag's surface, not its material.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TagExtent {
    pub tag: String,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub size: [f64; 3],
    pub center: [f64; 3],
    /// How many faces of the finished part carry this tag. The box is the
    /// exact extent of those faces, from the kernel, not a sample.
    pub faces: usize,
    /// How many nodes of the script wrote this tag: eight `.tag("nub")` calls
    /// are one name, one box, and `nodes: 8`.
    pub nodes: usize,
}

/// An edge treatment, as a handle a caller can inspect.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Treatment {
    /// Intent-graph node index — the handle `inspect_edge_target` takes.
    pub node: usize,
    /// `fillet` or `chamfer`, the op rather than the DSL method that wrote it.
    pub op: String,
    /// Radius for a fillet, distance for a chamfer. The authored parameter, not
    /// a measurement: what the treatment did is `inspect_edge_target`'s answer.
    pub amount_mm: f64,
    /// For a chamfer with unequal legs, the face `amount_mm` lies on, as the
    /// script names it: `"-z"`, or `{ on: "lip" }`. Both legs were measured
    /// on the built solid before the part was returned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// With `face`: the distance on each edge's other face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_mm: Option<f64>,
    /// With `face`, in place of `other_mm`: the bevel's angle to that face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    /// `tangent` (G1) or `curvature` (G2), for a fillet. `.smooth()` and
    /// `.squircle()` are DSL spellings of a G2 fillet, so without this a caller
    /// that wrote one cannot tell its request survived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuity: Option<String>,
    /// Cuts made again after this treatment, inner first: its stripe ran over
    /// a hole they cut, so it was built before them and the hole stays through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_cuts: Vec<usize>,
    /// How many edges the selector actually resolved to on the shape this
    /// treatment ran against — measured, not the `.expect()` the script
    /// wrote. For an `.edges(...)` selection it is counted the way `.expect`
    /// counts: paste it into `.expect({ count })` so the next edit fails
    /// aloud instead of treating something else. For a `.vertices(...)`
    /// selection it counts the corners, as `.expect` there does. Absent only
    /// when the kernel that built the part did not report it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edges: Option<usize>,
    /// Present when the selector caught inside and outside corners together,
    /// saying how many of each and which `dihedral` keeps only one kind: a
    /// seam fillet whose selector also took a rim rounds both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mixed_corners: Option<String>,
}

/// What one image shows, in the snapshot.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RenderedView {
    /// `iso`, `front`, `top`, …, or `close-up`.
    pub view: String,
    /// What a close-up is of and where it is taken from. Absent on a view of the whole part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_up: Option<CloseUp>,
    pub width: u32,
    pub height: u32,
    /// Which way this view looks, in model axes.
    pub axes: ViewAxes,
    /// Present only for a tag-region map: which tag owns which colour, and how
    /// much of the visible surface each one covers in *this* view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regions: Option<Vec<Region>>,
    /// Visible surface no tag claimed, 0 to 1. High means the script names
    /// little of its own work, so most of the part cannot be selected by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unclaimed_fraction: Option<f64>,
    /// Where this view was cut open, if it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<SectionCut>,
    /// What the ruler drawn along the bottom of this view is worth, mm, and
    /// how many pixels long it is. A render is otherwise an object floating
    /// at an unknown scale, which is what a size judgement cannot be made
    /// from; quote this rather than estimating from the picture, and read
    /// `size` rather than either. Absent on a region map, which is an
    /// instrument read by colour and carries no rule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_px: Option<u32>,
    /// The bodies this view is fitted to: every body of the part, never a
    /// reference, so the frame, the ruler and a section's default plane are
    /// the part's however large the wall it mounts on is drawn beside it.
    /// Present only when the part has reference bodies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framed_on: Option<Vec<String>>,
    /// Reference bodies with no pixel in this view: outside the frame, or
    /// hidden behind the part or another reference. Measured off the
    /// picture; present with `framed_on`, and empty when every reference
    /// shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references_out_of_view: Option<Vec<String>>,
    /// How a reference body is drawn ([`REFERENCE_FRAMING`]), said in every
    /// view that has one, so a reader of the picture knows the blue is not
    /// the part, and that grey seen through it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
    /// Present when this view looks across a flat part and sees only its
    /// edge, naming the views that see its face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_on: Option<String>,
    /// The same image as a PNG file, for a person to open or a caller to
    /// attach. Set by the transport that kept it; the pixels ride inline too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// On a hosted parcad, a signed link that fetches that PNG with no token
    /// until it expires; `markdown` then points here. Absent on a machine of
    /// your own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The file as a Markdown image, to paste into a reply: `url` where there
    /// is one, else `path`. Codex shows the user no picture a tool returns,
    /// but renders this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
}

/// What a view with reference bodies says about its frame: the rule, once,
/// beside the measured `framed_on` and `references_out_of_view`.
pub const REFERENCE_FRAMING: &str = "fitted to the part alone, ruler included; a reference body is see-through \
                                     blue, drawn over the part where it is in front of it and hidden where it is \
                                     behind it, and cut off at the frame's edge";

/// Where the camera for one view was, said in the part's own axes.
///
/// **A view name is absolute, not part-relative.** `front` looks along +Y and
/// shows the XZ plane whichever way the part faces, so a part whose length runs
/// along X gets its side elevation drawn under the name `front`. That is
/// consistent and it is still misleading: a session read `front` as the front of
/// its car and misread two rounds of images before it clicked. `section` already
/// reports the plane it resolved for exactly this reason, and this is that
/// precedent applied to the camera.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ViewAxes {
    /// Unit vector, in model space, that the camera looks along: `[0, 1, 0]`
    /// for `front`. Something at a larger coordinate along it is further away.
    pub looks_along: [f64; 3],
    /// Model direction that is up in the image — `[0, 0, 1]` for every view but
    /// `top` and `bottom`.
    pub up: [f64; 3],
    /// Model direction that is right in the image.
    pub right: [f64; 3],
    /// The same three as a sentence, which is the form that gets read:
    /// "looks along +y and shows the xz plane, with +x right and +z up".
    pub summary: String,
}

/// One tag's share of a view.
///
/// A restatement of `parcad_core::tags::RegionEntry` rather than a re-export:
/// core does not depend on `schemars` and should not start, since a JSON schema
/// is a fact about this wire format and not about the geometry.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Region {
    pub tag: String,
    /// `#rrggbb`, as painted in the image.
    pub color: String,
    pub pixels: usize,
    /// Share of the part's visible surface in this view, 0 to 1.
    pub fraction: f64,
    /// Whether any pixel here is coloured for this tag. A tag that is genuinely
    /// in the model but hidden from this angle is the case worth stating:
    /// without it, a caller concludes its edit did nothing. A pixel takes its
    /// face's nearest tag, so a union's or a cut's own tag — whose faces all
    /// carry a name authored nearer the primitive — colours no pixel and
    /// reads false while its box in `tag_extents` covers everything it names.
    /// A tag on a moved or mirrored copy is nearer than the tags it copied.
    pub visible: bool,
}

/// Copy each body's `.made()` and `.bought()` from the graph onto its report,
/// where the print check and a reader find them.
pub fn declare_processes(doc: &Doc, named_bodies: &mut [BodyReport]) {
    let Some(declared) = doc.bodies() else { return };
    for report in named_bodies {
        if let Some(body) = declared.iter().find(|b| b.name == report.name) {
            report.made = body.made.as_ref().map(parcad_core::graph::Process::describe);
            report.bought = body.bought.clone();
        }
    }
}

/// Describe one evaluation.
///
/// Takes the document as well as the measurements because a treatment is a fact
/// about the graph: the kernel consumes a fillet and hands back a solid, so by
/// the time there is geometry there is nothing left to ask which node produced
/// it. Called once per evaluation, by [`evaluated`] — a transport that could ask
/// for a snapshot of its own is a transport that could ask for a different one.
pub fn describe(
    doc: &Doc,
    report: &parcad_core::PartReport,
    s: &parcad_occt::Success,
    (named_bodies, between_bodies): (Vec<BodyReport>, Vec<BodyFit>),
    (extents, unlocated): (Vec<TagExtent>, Vec<String>),
    kernel_ms: u64,
) -> EvaluationSnapshot {
    let kind = part_kind(s);
    let mut named_bodies = named_bodies;
    declare_processes(doc, &mut named_bodies);
    let whole = (
        [report.bounds.min.x, report.bounds.min.y, report.bounds.min.z],
        [report.bounds.max.x, report.bounds.max.y, report.bounds.max.z],
    );
    let bed = doc.brief.as_ref().and_then(|brief| brief.bed());
    let pieces = if kind == "solid" { print_layout::pieces(doc, s, whole, &named_bodies, &between_bodies) } else { Vec::new() };
    let solids: Vec<&BodyReport> = named_bodies.iter().filter(|b| b.kind == "solid" && !b.reference).collect();
    let (volume, watertight, non_manifold, centroid) = match kind {
        "solid" => (
            Some(round_mm(report.mass.volume_mm3)),
            Some(report.mesh.watertight),
            Some(report.mesh.non_manifold_edges),
            round_point([report.mass.centroid.x, report.mass.centroid.y, report.mass.centroid.z]),
        ),
        "mixed" => {
            let volume: f64 = solids.iter().filter_map(|b| b.volume_mm3).sum();
            let mut moment = [0.0; 3];
            for b in &solids {
                for (m, c) in moment.iter_mut().zip(b.centroid) {
                    *m += c * b.volume_mm3.unwrap_or(0.0);
                }
            }
            (
                Some(round_mm(volume)),
                Some(solids.iter().all(|b| b.watertight == Some(true))),
                Some(solids.iter().filter_map(|b| b.non_manifold_edges).sum()),
                round_point(moment.map(|m| if volume > 0.0 { m / volume } else { 0.0 })),
            )
        }
        // A one-body surface's centroid is set from its mesh by the caller.
        _ => (None, None, None, [0.0; 3]),
    };
    let references = s.reference_bodies();
    let surface_measures: Vec<&parcad_occt::SurfaceMeasure> = s
        .surfaces
        .iter()
        .filter(|m| !m.body.as_deref().is_some_and(|b| references.contains(&b)))
        .collect();
    let own: Vec<&BodyReport> = named_bodies.iter().filter(|b| !b.reference).collect();
    let surface_area: f64 = if s.bodies.is_empty() {
        report.mass.area_mm2
    } else {
        own.iter().filter(|b| b.kind == "surface").map(|b| b.area_mm2).sum()
    };
    let centroid = if kind == "surface" && !own.is_empty() {
        let mut moment = [0.0; 3];
        let area: f64 = own.iter().map(|b| b.area_mm2).sum();
        for b in &own {
            for (m, c) in moment.iter_mut().zip(b.centroid) {
                *m += c * b.area_mm2;
            }
        }
        round_point(moment.map(|m| if area > 0.0 { m / area } else { 0.0 }))
    } else {
        centroid
    };
    let apart = printed_apart(doc, &between_bodies);
    EvaluationSnapshot {
        verdicts: Verdicts {
            form: FormReport::of(s.edge_finish),
            joints: JointsReport::of(doc, &s.joints, &s.dropped_in, &between_bodies),
            openings: OpeningsReport::of(doc, &s.openings, &s.loosest, &s.faces, &[]),
            symmetry: SymmetryReport::of(&s.unmirrored, doc.brief.as_ref().and_then(|brief| brief.asymmetric.as_deref())),
            press_fit: PressFitReport::of_bodies(doc.brief.as_ref(), &named_bodies, &between_bodies),
            ..Verdicts::default()
        },
        units: report.units.clone(),
        kind,
        size: round_point([report.size.x, report.size.y, report.size.z]),
        bounds_min: round_point([
            report.bounds.min.x,
            report.bounds.min.y,
            report.bounds.min.z,
        ]),
        bounds_max: round_point([
            report.bounds.max.x,
            report.bounds.max.y,
            report.bounds.max.z,
        ]),
        volume_mm3: volume,
        area_mm2: round_mm(report.mass.area_mm2),
        centroid,
        // A build drawn first has no exact figures yet, which is not the integrals misreading.
        volume_note: (report.mass_from_mesh && !s.drawing).then_some(MESH_MASS_NOTE),
        surface: (!surface_measures.is_empty()).then(|| SurfaceSummary::of(&surface_measures, surface_area)),
        faces: Some(s.topology.faces),
        topological_edges: Some(s.topology.edges),
        triangles: report.mesh.triangles,
        resolution_mm: round_mm(report.mesh.resolution_mm),
        deviation_mm: None,
        curve_bound_mm: None,
        curve_bound: None,
        loft_wall_mm: None,
        facet_sag_mm: None,
        thickened_mm: None,
        offset_mm: None,
        patch_gap_mm: None,
        curvature_jump_per_mm: None,
        watertight,
        non_manifold_edges: non_manifold,
        bodies: report.mesh.bodies,
        voids: report.mesh.voids,
        named_bodies,
        between_bodies,
        mechanism: doc.mechanism.as_ref().and_then(|m| m.resolve().ok()).map(|linkage| checks::MechanismPath::from(&linkage)),
        stands_on: if kind == "solid" { report.stands_on.as_ref().map(StandsOn::from) } else { None },
        prints_on: match (pieces.is_empty(), &bed) {
            (true, _) => Vec::new(),
            (false, Some(bed)) => vec![print_layout::fit(&pieces, bed).into()],
            (false, None) => parcad_core::printers::usual_beds().iter().map(|bed| print_layout::fit(&pieces, bed).into()).collect(),
        },
        print_layout: print_layout::lay(pieces, bed),
        tags: report.tags.clone(),
        tag_extents: extents,
        unlocated_tags: unlocated,
        anchors: s.anchors.iter().map(AnchorReport::of).collect(),
        anchors_unmeasured: s.anchors_unmeasured,
        holes: Vec::new(),
        holes_note: None,
        openings: s.openings.clone(),
        loosest: s.loosest.clone(),
        collisions: s.collisions.iter().map(Collision::from).collect(),
        materials: authored_materials(doc),
        printed_apart: apart,
        treatments: treatments(doc, &s.treatment_edges),
        uneven_finish: s.uneven_finish.iter().map(FinishFinding::of).collect(),
        unused_nodes: report.total_nodes.saturating_sub(report.live_nodes),
        notes: None,
        backend: "brep".to_string(),
        kernel_ms,
        reused_build: false,
        // Nothing is drawn unless a caller asks: a render costs more than the
        // measurements above, and most calls only want the numbers.
        views: Vec::new(),
    }
}

fn authored_materials(doc: &Doc) -> usize {
    let mut seen: Vec<&parcad_core::graph::Material> = Vec::new();
    for material in doc.body_materials().into_iter().flatten() {
        if !seen.contains(&material) {
            seen.push(material);
        }
    }
    seen.len()
}

/// The names a selector can use, each once in authoring order: eight nodes
/// tagged `nub` are one name, and `tag_extents` carries the eight.
pub fn selector_names(doc: &Doc) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (_, tag) in doc.tags() {
        if !names.iter().any(|n| n == tag) {
            names.push(tag.to_string());
        }
    }
    names
}

/// Every tag's extent as the kernel measured it, restated with its size and
/// centre and rounded like every other length in a reply.
pub fn tag_extents(doc: &Doc, s: &parcad_occt::Success) -> (Vec<TagExtent>, Vec<String>) {
    let authored = doc.tags();
    let extents = s
        .tag_extents
        .iter()
        .map(|e| {
            let size = [e.max[0] - e.min[0], e.max[1] - e.min[1], e.max[2] - e.min[2]];
            let center = [
                (e.max[0] + e.min[0]) / 2.0,
                (e.max[1] + e.min[1]) / 2.0,
                (e.max[2] + e.min[2]) / 2.0,
            ];
            TagExtent {
                tag: e.tag.clone(),
                bounds_min: round_point(e.min),
                bounds_max: round_point(e.max),
                size: round_point(size),
                center: round_point(center),
                faces: e.faces,
                nodes: authored.iter().filter(|(_, name)| *name == e.tag).count(),
            }
        })
        .collect();
    (extents, s.unlocated_tags.clone())
}

/// The edge treatments the root depends on, in dependency order.
///
/// Only live nodes: a fillet the root does not reach is not in the part, and
/// offering it as something to inspect sends a caller to look at geometry that
/// was never built. `PartReport::live_nodes` already reports that a document has
/// dead nodes; this is the same fact applied to one kind of them.
///
/// The match is exhaustive on purpose. A new treatment op fails to compile here
/// rather than silently never appearing — which is what a `matches!` over op
/// name strings does, and did.
pub fn treatments(doc: &Doc, resolved: &[parcad_occt::protocol::TreatmentEdges]) -> Vec<Treatment> {
    let resolved_at = |node: usize| resolved.iter().find(|t| t.node == node);
    let edges_of = |node: usize| resolved_at(node).map(|t| t.edges);
    let mixed_at = |node: usize| resolved_at(node).and_then(mixed_corners);
    let before_cuts_of = |node: usize| resolved_at(node).map(|t| t.before_cuts.clone()).unwrap_or_default();
    let Ok(order) = doc.topo_order() else {
        // An unorderable graph has no live nodes to report. It also cannot have
        // evaluated, so this is unreachable from `snapshot`; returning nothing
        // is still the honest answer rather than falling back to every node.
        return Vec::new();
    };

    order
        .into_iter()
        .filter_map(|node| {
            let treatment = match &doc.nodes.get(node)?.op {
                Op::Fillet { radius, recipe, .. } => Treatment {
                    node,
                    op: "fillet".to_string(),
                    amount_mm: *radius,
                    face: None,
                    other_mm: None,
                    angle_deg: None,
                    continuity: Some(
                        match recipe.continuity {
                            parcad_core::graph::FilletContinuity::Tangent => "tangent",
                            parcad_core::graph::FilletContinuity::Curvature => "curvature",
                        }
                        .to_string(),
                    ),
                    before_cuts: before_cuts_of(node),
                    edges: edges_of(node),
                    mixed_corners: mixed_at(node),
                },
                Op::Chamfer { distance, unequal, .. } => Treatment {
                    node,
                    op: "chamfer".to_string(),
                    amount_mm: *distance,
                    face: unequal.as_ref().map(|legs| legs.face.written().trim_matches('"').to_owned()),
                    other_mm: unequal.as_ref().and_then(|legs| legs.other),
                    angle_deg: unequal.as_ref().and_then(|legs| legs.angle),
                    continuity: None,
                    before_cuts: before_cuts_of(node),
                    edges: edges_of(node),
                    mixed_corners: mixed_at(node),
                },
                Op::Cuboid { .. }
                | Op::Sphere { .. }
                | Op::Cylinder { .. }
                | Op::Torus { .. }
                | Op::Revolve { .. }
                | Op::Extrude { .. }
                | Op::Loft { .. }
                | Op::Sweep { .. }
                | Op::Thread { .. }
                | Op::Bodies { .. }
                | Op::Union { .. }
                | Op::Difference { .. }
                | Op::Intersection { .. }
                | Op::Translate { .. }
                | Op::Rotate { .. }
                | Op::Scale { .. }
                | Op::Mirror { .. }
                | Op::Offset { .. }
                | Op::Shell { .. }
                | Op::BridgeHoles { .. }
                | Op::TeardropHoles { .. }
                | Op::SplitAt { .. }
                | Op::Pin { .. } | Op::Mark { .. }
                | Op::StepIn { .. } | Op::PocketFor { .. }
                | Op::Piece { .. }
                | Op::SurfaceExtrude { .. }
                | Op::SurfaceRevolve { .. }
                | Op::SurfaceLoft { .. }
                | Op::SurfaceSweep { .. }
                | Op::Patch { .. }
                | Op::Stitch { .. }
                | Op::Trim { .. }
                | Op::Thicken { .. }
                | Op::OffsetSurface { .. } | Op::Place { .. } | Op::DefineAnchor { .. } => return None,
            };
            Some(treatment)
        })
        .collect()
}

/// One place a body's edge finish is not carried through.
#[derive(Serialize, Clone, Debug, schemars::JsonSchema)]
pub struct FinishFinding {
    /// `sharp_sibling`: edges that are alike — made by the same features,
    /// the same curve and length, turning the same way — where all but one
    /// or two wear one treatment. `blend_ends`: a blend that stops where the
    /// edge it is on runs on sharp with no corner between.
    pub kind: &'static str,
    /// The finding in one sentence, with its counts and measurements.
    pub what: String,
    /// The named body it is on, for a part in several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The tags of the two faces the edges lie between, where both carry one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    /// Where: the middle of each sharp edge, or the point a blend stops at.
    pub at: Vec<[f64; 3]>,
}

impl FinishFinding {
    pub fn of(found: &parcad_occt::protocol::UnevenFinish) -> Self {
        use parcad_occt::protocol::Uneven;
        let amount = round_mm(found.amount_mm);
        // A treatment as the script writes it; a round no fillet made was drawn in a section.
        let worn = match (found.treatment.as_str(), &found.unequal) {
            ("round", _) => format!("a {amount} mm round"),
            (op, Some(legs)) => format!("{op}({amount}, {legs})"),
            (op, None) => format!("{op}({amount})"),
        };
        let mm = |v: f64| (v * 10.0).round() / 10.0;
        match &found.found {
            Uneven::SharpSibling { alike, treated, curve, length_mm, convex, angle_deg, between, sharp_at } => {
                let sharp = alike - treated;
                let run = match curve.as_str() {
                    "line" => format!("straight, {} mm", mm(*length_mm)),
                    "circle" => format!("circles of {} mm diameter", mm(length_mm / std::f64::consts::PI)),
                    "arc" => format!("arcs {} mm long", mm(*length_mm)),
                    _ => format!("curves {} mm long", mm(*length_mm)),
                };
                let side = if *convex { "outside" } else { "inside" };
                let turn = if (angle_deg - 90.0).abs() < 0.5 { String::new() } else { format!(" turning {}°", mm(*angle_deg)) };
                Self {
                    kind: "sharp_sibling",
                    what: if sharp == 1 {
                        format!(
                            "{alike} like edges ({run}, {side} corners{turn}): {treated} wear {worn}, 1 is sharp. \
                             If the sharp one is meant, leave it; otherwise treat it like the others"
                        )
                    } else {
                        format!(
                            "{alike} like edges ({run}, {side} corners{turn}): {treated} wear {worn}, {sharp} are sharp. \
                             If the sharp ones are meant, leave them; otherwise treat them like the others"
                        )
                    },
                    body: found.body.clone(),
                    between: between.clone(),
                    at: sharp_at.iter().map(|p| round_point(*p)).collect(),
                }
            }
            Uneven::BlendEnds { blend_mm, ends_at, sharp_mm, .. } => Self {
                kind: "blend_ends",
                what: format!(
                    "{} runs {} mm and stops; the edge it is on goes on sharp for {} mm with no corner between. \
                     Carry the blend along it, or end it at a corner",
                    worn.replacen("a ", "A ", 1),
                    mm(*blend_mm),
                    mm(*sharp_mm),
                ),
                body: found.body.clone(),
                between: None,
                at: vec![round_point(*ends_at)],
            },
        }
    }
}

/// The sentence for a selection that spans both kinds of corner, which is
/// how a seam fillet came to round a rim as well and report only `edges: 2`.
fn mixed_corners(resolved: &parcad_occt::protocol::TreatmentEdges) -> Option<String> {
    let (concave, convex) = (resolved.concave, resolved.convex);
    (concave > 0 && convex > 0).then(|| {
        format!(
            "{concave} concave, {convex} convex: this selector caught inside and outside corners \
             together. Unless both were meant, add dihedral: \"concave\" to treat only the inside \
             seams, or dihedral: \"convex\" for only the outside edges"
        )
    })
}

/// The part an export describes, so a caller need not evaluate it again to
/// know whether the file is fit to print.
#[derive(Serialize, Clone, Debug, schemars::JsonSchema)]
pub struct ExportMeasured {
    /// `solid`, `surface` or `mixed`, as `evaluate_part` says.
    pub kind: &'static str,
    pub size: [f64; 3],
    /// The part's, as `evaluate_part` reports it, not the triangles'; absent
    /// when the file holds only surfaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watertight: Option<bool>,
    /// Free-standing pieces in the file; for a part in several named bodies,
    /// their number when every body is intact.
    pub bodies: usize,
    pub voids: usize,
    /// The named bodies the file holds — a solid each in STEP, an object each
    /// in 3MF, all of their triangles in one STL — each measured alone. Empty
    /// for a one-solid file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named_bodies: Vec<BodyReport>,
    /// How those bodies sit against each other, as `evaluate_part` reports.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub between_bodies: Vec<BodyFit>,
    /// For STL and 3MF, the furthest any triangle in the file sits from the
    /// true surface, in mm. Absent for STEP, whose surfaces are exact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflection_mm: Option<f64>,
    /// True when the file came from a build already made for this graph.
    pub reused_build: bool,
    /// In a 3MF, bodies that touch, wear different colours and are each an
    /// object of their own, as `evaluate_part`'s `printed_apart` says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printed_apart: Option<String>,
    /// In a 3MF, that its pieces stand on the bed as they print rather than
    /// as drawn, and which are turned; absent when nothing moved.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub laid: String,
}

impl ExportMeasured {
    pub fn of(
        report: &parcad_core::PartReport,
        s: &parcad_occt::Success,
        (named_bodies, between_bodies): (Vec<BodyReport>, Vec<BodyFit>),
        deflection_mm: Option<f64>,
        reused_build: bool,
    ) -> Self {
        let kind = part_kind(s);
        let solids = || named_bodies.iter().filter(|b| b.kind == "solid");
        Self {
            kind,
            size: round_point([report.size.x, report.size.y, report.size.z]),
            volume_mm3: match kind {
                "solid" => Some(round_mm(report.mass.volume_mm3)),
                "mixed" => Some(round_mm(solids().filter_map(|b| b.volume_mm3).sum())),
                _ => None,
            },
            watertight: match kind {
                "solid" => Some(report.mesh.watertight),
                "mixed" => Some(solids().all(|b| b.watertight == Some(true))),
                _ => None,
            },
            bodies: report.mesh.bodies,
            voids: report.mesh.voids,
            named_bodies,
            between_bodies,
            deflection_mm: deflection_mm.map(round_mm),
            reused_build,
            laid: String::new(),
            printed_apart: None,
        }
    }
}

/// Bodies a slicer would lay on the bed apart though they look like colours
/// of one print: they touch or overlap, wear different colours, and no one
/// `printedTogether` holds both. A lid on its box touches too, so this names
/// them and the word rather than gathering them.
pub fn printed_apart(doc: &Doc, fits: &[BodyFit]) -> Option<String> {
    let declared = doc.bodies()?;
    let materials = doc.body_materials();
    let look = |name: &str| {
        let at = declared.iter().position(|b| b.name == name)?;
        let body = &declared[at];
        let printed = !body.reference && body.made.is_none() && body.bought.is_none();
        let color = materials.get(at).copied().flatten().and_then(|m| m.rgb())?;
        printed.then_some((color, body.printed_together.as_deref()))
    };
    let mut groups: Vec<Vec<&str>> = Vec::new();
    for fit in fits.iter().filter(|f| f.verdict != "clear") {
        let (Some((color_a, object_a)), Some((color_b, object_b))) = (look(&fit.a), look(&fit.b)) else { continue };
        if color_a == color_b || (object_a.is_some() && object_a == object_b) {
            continue;
        }
        let (a, b) = (fit.a.as_str(), fit.b.as_str());
        let holding: Vec<usize> = groups.iter().enumerate().filter(|(_, g)| g.contains(&a) || g.contains(&b)).map(|(i, _)| i).collect();
        let mut merged: Vec<&str> = vec![a, b];
        for &i in holding.iter().rev() {
            merged.extend(groups.remove(i));
        }
        merged.sort_by_key(|name| declared.iter().position(|d| d.name == *name));
        merged.dedup();
        groups.push(merged);
    }
    let largest = groups.into_iter().max_by_key(Vec::len)?;
    const NAMED: usize = 6;
    let shown: Vec<String> = largest.iter().take(NAMED).map(|n| format!("`{n}`")).collect();
    let more = largest.len().saturating_sub(NAMED);
    let names = match (shown.split_last(), more) {
        (Some((last, rest)), 0) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        (_, 0) => shown.join(", "),
        _ => format!("{} and {more} more", shown.join(", ")),
    };
    let object_of = |name: &str| declared.iter().find(|d| d.name == name).and_then(|d| d.printed_together.as_deref());
    let existing = largest.iter().find_map(|n| object_of(n));
    let how = match existing {
        Some(object) => format!("add the others to printedTogether {object:?} beside the bodies already in it"),
        None => format!("return them all in one {{ name: printedTogether({{ {} }}) }}", largest.join(", ")),
    };
    Some(format!(
        "{names} touch and wear different colours, and a 3MF makes each its own object, which a slicer lays on \
         the bed apart. If they print as one object in several colours, {how}; a lid printed beside its box \
         stays apart."
    ))
}

/// Measure a B-rep result off its welded mesh, and hand back that surface.
///
/// Worth doing even though OCCT can report its own mass properties: running the
/// kernel's mesh through our own watertightness check is an independent test of
/// the thing we actually hand to a printer. A B-rep can be valid and still
/// tessellate into a mesh with holes.
pub fn measure_brep(
    doc: &Doc,
    s: &parcad_occt::Success,
) -> Result<(parcad_core::PartReport, Tessellation), String> {
    // The part's mesh only: a reference body is drawn beside the part and is
    // in no measurement of it and no file.
    let (vertices, triangles) = s.part_mesh();

    // Weld before measuring. OCCT triangulates face by face, so every shared
    // edge arrives as two coincident copies of its vertices; the surface has no
    // gap but the index graph does, and an unwelded check calls a perfectly
    // closed solid non-manifold.
    let tess = Tessellation {
        vertices,
        triangles,
        // Not a grid spacing here but a deflection bound: the furthest a
        // triangle may sit from the true surface. Same role, better guarantee.
        resolution_mm: s.deflection_mm,
    }
    .welded();

    let tight = parcad_core::measure::Aabb::from_points(&tess.vertices)
        .ok_or_else(|| "the kernel returned a mesh with no vertices".to_string())?;

    let (mass, mass_from_mesh) = parcad_occt::protocol::mass_or(
        s.mass.as_ref(),
        parcad_core::measure::mass_properties(&tess.vertices, &tess.triangles),
    );
    let report = parcad_core::PartReport {
        units: doc.units.clone(),
        bounds: tight,
        size: tight.size(),
        framing_bounds: parcad_core::measure::bounds(doc).map_err(|e| format!("{e:#}"))?,
        mass,
        mass_from_mesh,
        mesh: tess.stats(),
        stands_on: tess.bed_contact(),
        tags: selector_names(doc),
        live_nodes: doc.topo_order().map_err(|e| format!("{e:#}"))?.len(),
        total_nodes: doc.nodes.len(),
    };
    Ok((report, tess))
}

#[cfg(test)]
mod tests {
    use super::*;
    use parcad_occt::protocol::{BodyKind, Success, TagBounds, Timings, Topology, TreatmentEdges};

    fn doc(json: serde_json::Value) -> Doc {
        parse_graph(json).unwrap()
    }

    /// A worker's answer with nothing in it, for a test to fill the fields it reads.
    fn nothing_built() -> Success {
        Success {
            positions: Vec::new(),
            normals: Vec::new(),
            indices: Vec::new(),
            face_runs: Vec::new(),
            faces: Vec::new(),
            deflection_mm: 0.01,
            deviation_mm: None,
            loft_wall_mm: None,
            facet_sag_mm: None,
            thickened_mm: None,
            offset_mm: None,
            patch_gap_mm: None,
            curvature_jump_per_mm: None,
            kind: BodyKind::default(),
            surfaces: Vec::new(),
            edges: Vec::new(),
            topology: Topology { faces: 0, edges: 0 },
            bodies: Vec::new(),
            between: Vec::new(),
            pairs_left: 0,
            drawing: false,
            tag_extents: Vec::new(),
            unlocated_tags: Vec::new(),
            collisions: Vec::new(),
            overhang: Vec::new(),
            treatment_edges: Vec::new(),
            uneven_finish: Vec::new(),
            openings: Vec::new(),
            loosest: Vec::new(),
            unmirrored: Vec::new(),
            joints: Vec::new(),
            dropped_in: Vec::new(),
            anchors: Vec::new(),
            anchors_unmeasured: 0,
            edge_finish: Default::default(),
            mass: None,
            timings: Timings::default(),
            step_path: None,
            stl_path: None,
        }
    }

    /// A slab with eight nubs answered `"tags": ["nub", … ×8, "holder"]` while
    /// `tag_extents` beside it carried one `nub`. Selectors match by name.
    #[test]
    fn a_tag_written_by_many_nodes_is_one_name_and_counts_its_nodes() {
        let doc = doc(serde_json::json!({ "units": "mm", "root": 3, "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 2 }, "tag": "holder" },
            { "op": "cylinder", "r": 1, "h": 1, "tag": "nub" },
            { "op": "cylinder", "r": 1, "h": 1, "tag": "nub" },
            { "op": "union", "children": [0, 1, 2], "blend": 0 },
        ] }));
        assert_eq!(selector_names(&doc), ["holder", "nub"]);
        let success = Success {
            tag_extents: vec![
                TagBounds { tag: "holder".into(), min: [0.0; 3], max: [10.0, 10.0, 2.0], faces: 6 },
                TagBounds { tag: "nub".into(), min: [0.0; 3], max: [2.0, 2.0, 1.0], faces: 4 },
            ],
            ..nothing_built()
        };
        let (extents, _) = tag_extents(&doc, &success);
        let nodes: Vec<(&str, usize)> = extents.iter().map(|e| (e.tag.as_str(), e.nodes)).collect();
        assert_eq!(nodes, [("holder", 1), ("nub", 2)]);
    }

    /// A reference body is measured and drawn, and is in no file and no
    /// whole-part number: two unit cubes, one a reference, are one body of
    /// one cubic millimetre whose STL holds twelve triangles.
    #[test]
    fn a_reference_body_is_measured_but_absent_from_the_part_and_the_export() {
        let cube = |origin: [f32; 3]| -> (Vec<f32>, Vec<u32>) {
            let mut positions = Vec::new();
            for i in 0..8u32 {
                positions.extend([
                    origin[0] + (i & 1) as f32,
                    origin[1] + ((i >> 1) & 1) as f32,
                    origin[2] + ((i >> 2) & 1) as f32,
                ]);
            }
            let indices = vec![
                0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5,
            ];
            (positions, indices)
        };
        let (mut positions, mut indices) = cube([0.0, 0.0, 0.0]);
        let (far_positions, far_indices) = cube([5.0, 0.0, 2.0]);
        positions.extend(far_positions);
        indices.extend(far_indices.iter().map(|i| i + 8));
        let span = |name: &str, reference: bool, start: usize| parcad_occt::protocol::BodySpan {
            name: name.into(),
            kind: BodyKind::default(),
            reference,
            faces: 6,
            edges: 12,
            triangle_start: start,
            triangle_count: 12,
            mass: None,
        };
        let success = Success {
            positions,
            indices,
            topology: Topology { faces: 6, edges: 12 },
            bodies: vec![span("near", false, 0), span("far", true, 12)],
            ..nothing_built()
        };
        let doc = doc(serde_json::json!({ "units": "mm", "root": 2, "nodes": [
            { "op": "cuboid", "size": { "x": 1, "y": 1, "z": 1 } },
            { "op": "cuboid", "size": { "x": 1, "y": 1, "z": 1 } },
            { "op": "bodies", "bodies": [{ "name": "near", "child": 0 }, { "name": "far", "child": 1, "reference": true }] }
        ] }));
        let evaluated = evaluated(&doc, &success, 0, false).unwrap();
        let snapshot = &evaluated.snapshot;
        assert_eq!(snapshot.bodies, 1);
        assert_eq!(snapshot.volume_mm3, Some(1.0));
        assert_eq!(snapshot.size, [1.0, 1.0, 1.0]);
        assert_eq!(snapshot.faces, Some(6));
        let flags: Vec<(&str, bool)> = snapshot.named_bodies.iter().map(|b| (b.name.as_str(), b.reference)).collect();
        assert_eq!(flags, [("near", false), ("far", true)]);
        assert_eq!(snapshot.named_bodies[1].volume_mm3, Some(1.0), "a reference is still measured");
        assert_eq!(evaluated.reference_bodies, ["far"]);
        // A view is framed on the part: the reference five units out is
        // drawn where it falls inside that frame, and never widens it.
        assert_eq!((evaluated.bounds.max.x, snapshot.bounds_max[0]), (1.0, 1.0));
        let (bytes, measured) = stl(&doc, &success, false).unwrap();
        assert_eq!(bytes.len(), 84 + 12 * 50, "twelve triangles: the reference is not in the file");
        assert_eq!((measured.bodies, measured.volume_mm3), (1, Some(1.0)));
        let named: Vec<&str> = measured.named_bodies.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(named, ["near", "far"], "the file's report still says what the reference measured");
        assert!(measured.named_bodies[1].reference);
    }

    /// The reply's volume, area and centroid are the worker's B-rep figures
    /// when it sends them, and the mesh's — said in `volume_note` — when it
    /// could not trust its integrals on this part.
    #[test]
    fn the_reply_reads_the_b_rep_s_figures_and_says_when_it_cannot() {
        let positions: Vec<f32> = (0..8u32)
            .flat_map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32])
            .collect();
        let indices = vec![
            0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5,
        ];
        let success = |mass| Success {
            positions: positions.clone(),
            normals: Vec::new(),
            indices: indices.clone(),
            face_runs: Vec::new(),
            faces: Vec::new(),
            deflection_mm: 0.01,
            deviation_mm: None,
            loft_wall_mm: None,
            facet_sag_mm: None,
            thickened_mm: None,
            offset_mm: None,
            patch_gap_mm: None,
            curvature_jump_per_mm: None,
            kind: BodyKind::default(),
            surfaces: Vec::new(),
            edges: Vec::new(),
            topology: Topology { faces: 6, edges: 12 },
            bodies: Vec::new(),
            between: Vec::new(),
            pairs_left: 0,
            drawing: false,
            tag_extents: Vec::new(),
            unlocated_tags: Vec::new(),
            collisions: Vec::new(),
            overhang: Vec::new(),
            treatment_edges: Vec::new(),
            uneven_finish: Vec::new(),
            openings: Vec::new(),
            loosest: Vec::new(),
            unmirrored: Vec::new(),
            joints: Vec::new(),
            dropped_in: Vec::new(),
            anchors: Vec::new(),
            anchors_unmeasured: 0,
            edge_finish: Default::default(),
            mass,
            timings: Timings::default(),
            step_path: None,
            stl_path: None,
        };
        let doc = doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
            { "op": "cuboid", "size": { "x": 1, "y": 1, "z": 1 } },
        ] }));
        // Figures no unit cube's mesh could give, so they can only have come from the worker.
        let exact = parcad_occt::ExactMass { volume_mm3: Some(1.25), area_mm2: 6.5, centroid: [0.5, 0.5, 0.25] };
        let snapshot = evaluated(&doc, &success(Some(exact)), 0, false).unwrap().snapshot;
        assert_eq!((snapshot.volume_mm3, snapshot.area_mm2, snapshot.centroid), (Some(1.25), 6.5, [0.5, 0.5, 0.25]));
        assert_eq!(snapshot.volume_note, None);

        let snapshot = evaluated(&doc, &success(None), 0, false).unwrap().snapshot;
        assert_eq!((snapshot.volume_mm3, snapshot.area_mm2), (Some(1.0), 6.0));
        assert!(snapshot.volume_note.is_some_and(|note| note.contains("mesh's")), "{:?}", snapshot.volume_note);
    }

    /// The sentences a model reads for an uneven finish: a treatment by the
    /// call that writes it, a drawn round by its size, and one edge or two.
    #[test]
    fn an_uneven_finish_is_said_in_one_sentence() {
        use parcad_occt::protocol::{Uneven, UnevenFinish};
        let sibling = |treatment: &str, alike, convex, angle_deg| UnevenFinish {
            body: None,
            treatment: treatment.into(),
            amount_mm: 6.0,
            unequal: None,
            found: Uneven::SharpSibling {
                alike,
                treated: 4,
                curve: "line".into(),
                length_mm: 20.04,
                convex,
                angle_deg,
                between: None,
                sharp_at: vec![[-30.0, 30.0, 10.0004]],
            },
        };
        let one = FinishFinding::of(&sibling("fillet", 5, true, 90.0));
        assert_eq!(
            one.what,
            "5 like edges (straight, 20 mm, outside corners): 4 wear fillet(6), 1 is sharp. \
             If the sharp one is meant, leave it; otherwise treat it like the others"
        );
        assert_eq!((one.kind, one.at), ("sharp_sibling", vec![[-30.0, 30.0, 10.0]]));
        let two = FinishFinding::of(&sibling("round", 6, false, 60.0));
        assert_eq!(
            two.what,
            "6 like edges (straight, 20 mm, inside corners turning 60°): 4 wear a 6 mm round, 2 are sharp. \
             If the sharp ones are meant, leave them; otherwise treat them like the others"
        );
        let relief = FinishFinding::of(&UnevenFinish {
            amount_mm: 1.2,
            unequal: Some(r#"{ face: "-z", other: 0.4 }"#.into()),
            ..sibling("chamfer", 5, true, 90.0)
        });
        assert!(relief.what.contains(r#"4 wear chamfer(1.2, { face: "-z", other: 0.4 }), 1 is sharp"#), "{}", relief.what);
        let ends = FinishFinding::of(&UnevenFinish {
            body: Some("key0".into()),
            treatment: "round".into(),
            amount_mm: 1.5,
            unequal: None,
            found: Uneven::BlendEnds { blend_mm: 21.57, blend_at: [0.0; 3], ends_at: [-33.9686, -69.9376, 19.5884], sharp_mm: 34.569, pieces: 3 },
        });
        assert_eq!(
            ends.what,
            "A 1.5 mm round runs 21.6 mm and stops; the edge it is on goes on sharp for 34.6 mm with no corner between. \
             Carry the blend along it, or end it at a corner"
        );
        assert_eq!((ends.kind, ends.body.as_deref(), ends.at), ("blend_ends", Some("key0"), vec![[-33.969, -69.938, 19.588]]));
    }

    /// The count a treatment resolved to is the kernel's, reported beside the
    /// treatment so `.expect({ count })` has a number to be written from.
    #[test]
    fn a_treatment_reports_the_edge_count_the_kernel_resolved() {
        let doc = doc(serde_json::json!({ "units": "mm", "root": 1, "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            { "op": "fillet", "child": 0, "radius": 1, "selector": "|Z" },
        ] }));
        let reported = treatments(&doc, &[TreatmentEdges { node: 1, edges: 4, convex: 4, concave: 0, before_cuts: Vec::new() }]);
        assert_eq!(reported[0].edges, Some(4));
        let json = serde_json::to_value(&reported[0]).unwrap();
        assert_eq!(json["edges"], 4);
        assert!(json.get("mixed_corners").is_none(), "one kind of corner is not news: {json}");
        // A kernel that did not say leaves the field out rather than writing 0.
        let json = serde_json::to_value(&treatments(&doc, &[])[0]).unwrap();
        assert!(json.get("edges").is_none(), "{json}");
    }

    /// The retainer trial: a seam fillet whose query also took the rim of the
    /// cylinder, reported as `edges: 2` and nothing else.
    #[test]
    fn a_selection_across_both_kinds_of_corner_names_the_dihedral_that_keeps_one() {
        let doc = doc(serde_json::json!({ "units": "mm", "root": 1, "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            { "op": "chamfer", "child": 0, "distance": 1, "selector": { "curve": "circle" } },
        ] }));
        let reported = treatments(&doc, &[TreatmentEdges { node: 1, edges: 3, convex: 1, concave: 2, before_cuts: Vec::new() }]);
        let mixed = reported[0].mixed_corners.as_deref().expect("a mixed selection says so");
        assert!(mixed.starts_with("2 concave, 1 convex"), "{mixed}");
        assert!(mixed.contains(r#"dihedral: "concave""#) && mixed.contains(r#"dihedral: "convex""#), "{mixed}");
    }
}
