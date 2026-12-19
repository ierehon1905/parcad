//! What the application can do, with no opinion about who asked.
//!
//! Two transports reach this module: Tauri IPC from the desktop webview, and
//! HTTP from a browser pointed at the port the app hosts. Neither is allowed to
//! own modelling behaviour, because a capability that exists on one transport
//! and not the other is exactly the divergence this layer was extracted to stop
//! — the browser build used to be a frozen geometry fixture, and every `if
//! (!inTauri)` in the editor was a feature the two hosts disagreed about.
//!
//! One kernel sits behind the entry point: the exact B-rep one, which refuses
//! operations it cannot do faithfully, and whose every answer has real faces,
//! real edges and nominal dimensions. There used to be a second, implicit one
//! beside it for the window and the perception tools; docs/ARCHITECTURE.md
//! records why it went.

use crate::tenant::{self, Mode};
use parcad_core::graph::Doc;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

// What an evaluation *is* lives in its own crate, so ParCAD web
// compiles the same definition; every path a transport names stays `service::`.
pub use parcad_evaluation::{
    parse_graph, round_dir, round_fraction, round_mm, round_point, BodyFit, BodyReport, EvaluationSnapshot,
    Evaluated, ExportMeasured, PrintsOn, Region, RenderedView, SectionCut, StandsOn, TagExtent,
    Treatment, ViewAxes,
};
#[cfg(test)]
use parcad_evaluation::treatments;
pub use parcad_occt::MeshFor;
use parcad_evaluation::{body_reports, measure_brep};

/// The document of one named body on its own: the same graph with that
/// body's node as the root. What `export_part` builds when asked for one
/// body, so a body's file comes from the kernel run that would build it,
/// not from a slice of the compound.
pub fn body_doc(doc: &Doc, body: &str) -> Result<Doc, String> {
    let Some(bodies) = doc.bodies() else {
        return Err(format!(
            "this part is one solid, so there is no body called {body:?} to pick out; \
             leave `body` out, or return an object of named shapes such as \
             `return {{ base, lid }}`"
        ));
    };
    let Some(found) = bodies.iter().find(|b| b.name == body) else {
        let names: Vec<_> = bodies.iter().filter(|b| !b.reference).map(|b| format!("{:?}", b.name)).collect();
        return Err(format!(
            "no body called {body:?}; the part's bodies are {}",
            names.join(", ")
        ));
    };
    if found.reference {
        return Err(format!(
            "{body:?} is a reference body (.reference()), measured against the part and never \
             written to a file; export one of the part's own bodies, or leave `body` out"
        ));
    }
    let mut alone = doc.clone();
    alone.root = found.child;
    // A body alone carries no checks: they name the whole part's bodies.
    alone.checks.clear();
    Ok(alone)
}

/// One evaluated edge, for a caller that cannot point at one.
///
/// A restatement of `parcad_occt::EdgeCurve` without its polyline: the points
/// are what a viewport draws, and a hundred of them per edge is the difference
/// between a readable answer and a wall of coordinates.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EdgeEntity {
    pub id: String,
    pub center: [f64; 3],
    /// Unit direction for a straight edge; absent for a curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    pub length_mm: f64,
    /// The named body this edge is on, for a part that returns several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// One evaluated face, for a caller that cannot point at one.
///
/// The face-adjacency graph as text, which is where the CAD-specific
/// literature has converged: denser per token than any image, and it survives a
/// model with no vision at all. `adjacent` is the half that carries the part's
/// shape rather than its dimensions — "a plane at z=44" does not distinguish
/// the top of a plate from the floor of a pocket, and what it touches does.
///
/// Deliberately without the face's tags, which the wire carries for region
/// maps. Listed here they were measured to divert a model: asked which tags
/// a view cannot see, or where a tagged feature begins, every trial of a
/// round read the answer off face centroids in this list instead of the
/// region map or `tag_extents`, and read it wrong (docs/PERCEPTION.md §9).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct FaceEntity {
    /// `face@N`, spelled like `edge@N` and just as ephemeral: valid for this
    /// evaluation only, never an authored reference.
    pub id: String,
    /// `plane`, `cylinder`, `cone`, `sphere`, `torus`, `nurbs` or `other`.
    pub kind: String,
    pub area_mm2: f64,
    /// A point on the face — its centre of mass. This is where it *is*, which
    /// its surface definition does not say: every coaxial bore in a part shares
    /// an axis and an origin.
    pub centroid: [f64; 3],
    /// Outward normal of a plane, or the axis of anything turned about one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    /// The `face@N` ids this face shares an edge with.
    pub adjacent: Vec<String>,
    /// The named body this face is on, for a part that returns several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// The selectable edges of an evaluation.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Entities {
    /// Visible edge curves of the evaluated part. `id` is valid for this
    /// evaluation only and is never accepted as an authored reference — use it
    /// to work out a directional or topological selector, not to store one.
    pub edges: Vec<EdgeEntity>,
    /// How many edges the part has, when `edges` was truncated.
    pub total_edges: usize,
    /// The part's faces, with what each one is and what it touches.
    pub faces: Vec<FaceEntity>,
    /// How many faces the part has, when `faces` was truncated.
    pub total_faces: usize,
    /// The index the lists start at, when a caller asked for a later page.
    #[serde(skip_serializing_if = "is_zero")]
    pub from: usize,
    /// Where the next page starts, and the call that lists it, when either
    /// list stops short of its total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_from: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What a fillet or chamfer will act on, resolved before it runs.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TreatmentTarget {
    pub node: usize,
    /// How many edges this treatment applies to, where it is used once.
    /// `expect({ count })` on an `.edges()` selection asserts this, and a
    /// changed count then fails loudly.
    pub edge_count: usize,
    /// How many corners, for a `.vertices()` selection: what its
    /// `expect({ count })` asserts.
    pub vertex_count: usize,
    pub edges: Vec<EdgeEntity>,
    /// Tags whose live edge set is *exactly* this target. These are authored
    /// references: `{ generatedBy: tag }` selects the same edges and keeps
    /// selecting them as the model changes.
    pub equivalent_tags: Vec<String>,
}

/// Long enough to show a pattern, short enough that the answer is still visible.
///
/// A part with a knurl has hundreds of edges and listing them all buries the
/// answer, so a listing is capped and says how many there really were. The cap
/// lives here rather than in a transport for the same reason everything else in
/// this module does: two callers that disagree about how much of a part they
/// were shown are two callers looking at different parts.
const ENTITY_LIMIT: usize = 40;

fn entity(edge: &parcad_occt::EdgeCurve) -> EdgeEntity {
    let wide = |v: [f32; 3]| v.map(f64::from);
    EdgeEntity {
        id: edge.id.clone(),
        // Rounded like every other number: rmcp serialises a reply through a
        // `Value`, which widens an f32 to its seventeen-digit f64.
        center: round_point(wide(edge.center)),
        direction: edge.direction.map(|d| round_dir(wide(d))),
        length_mm: round_mm(f64::from(edge.length_mm)),
        body: edge.body.clone(),
    }
}

/// The edges of an evaluation, capped and counted.
/// Restate one measured face as the entity a caller reads.
///
/// Adjacency is renamed into the same `face@N` ids rather than left as bare
/// integers: a reader that has to remember two numbering schemes at once will
/// eventually mix them, and the ids cost nothing.
fn face_entity(index: usize, face: &parcad_occt::protocol::FaceSummary) -> FaceEntity {
    FaceEntity {
        id: format!("face@{index}"),
        kind: face.surface.kind.clone(),
        area_mm2: round_mm(face.area_mm2),
        centroid: round_point(face.centroid),
        direction: face.surface.direction.map(round_dir),
        radius_mm: face.surface.radius.map(round_mm),
        adjacent: face.adjacent.iter().map(|n| format!("face@{n}")).collect(),
        body: face.body.clone(),
    }
}

/// A page of the part's edges and faces, from `from`, each list at most
/// `ENTITY_LIMIT` long and the pair held under the reply budget together.
pub fn entities(evaluated: &Evaluated, from: usize) -> Entities {
    let all = evaluated.edges();
    let mut listed = Entities {
        edges: all.iter().skip(from).take(ENTITY_LIMIT).map(entity).collect(),
        total_edges: all.len(),
        faces: evaluated
            .faces
            .iter()
            .enumerate()
            .skip(from)
            .take(ENTITY_LIMIT)
            .map(|(index, face)| face_entity(index, face))
            .collect(),
        total_faces: evaluated.faces.len(),
        from,
        next_from: None,
        more: None,
    };
    while !crate::reply_budget::fits(&listed) && (listed.edges.len() > 1 || listed.faces.len() > 1) {
        if listed.faces.len() >= listed.edges.len() {
            listed.faces.pop();
        } else {
            listed.edges.pop();
        }
    }
    let short: Vec<usize> = [(listed.edges.len(), listed.total_edges), (listed.faces.len(), listed.total_faces)]
        .into_iter()
        .filter(|(shown, total)| from + shown < *total)
        .map(|(shown, _)| from + shown)
        .collect();
    if let Some(&next) = short.iter().min() {
        listed.next_from = Some(next);
        listed.more = Some(format!(
            "listed from {from}: {} of {} edges and {} of {} faces; list_entities with from: {next} lists the next",
            listed.edges.len(),
            listed.total_edges,
            listed.faces.len(),
            listed.total_faces
        ));
    }
    listed
}

/// Summarise a resolved treatment target.
///
/// The full [`parcad_occt::TargetPreview`] goes to the viewport, which draws
/// every curve it is given; this is the same resolution said in numbers, for a
/// caller that has to read it.
pub fn treatment_target(preview: &parcad_occt::TargetPreview) -> TreatmentTarget {
    TreatmentTarget {
        node: preview.node,
        edge_count: preview.edge_count,
        vertex_count: preview.vertex_count,
        edges: preview.edges.iter().take(ENTITY_LIMIT).map(entity).collect(),
        equivalent_tags: preview.provenance.clone(),
    }
}

/// A rendered view: the pixels, and what a caller needs to read them.
///
/// The two halves travel together but serialise apart. `summary` goes into the
/// [`EvaluationSnapshot`], where a caller reading numbers can see what was drawn
/// and what the colours mean; `image` is encoded by the transport in whatever
/// way that transport carries an image. Base64 inside the JSON would be the
/// worst of both: it inflates a structure meant to be read, and a model still
/// could not look at it.
pub struct Render {
    pub summary: RenderedView,
    pub image: parcad_core::render::Rgb,
}

/// Everything one render request produced.
pub struct Renders {
    pub views: Vec<Render>,
}

/// What one render request asks for.
#[derive(Debug, Clone, Copy)]
pub struct RenderSpec<'a> {
    pub views: &'a [parcad_core::view::View],
    /// Pixels per side.
    pub size: u32,
    /// Colour by owning tag instead of shading.
    pub regions: bool,
    /// Shade each face in its authored material rather than neutral grey.
    pub materials: bool,
    /// Cut the part open on a plane first.
    pub section: Option<parcad_core::view::Section>,
}

/// Draw the part.
///
/// Renders come off the exact kernel's tessellation, within `resolution_mm` of
/// the surface it measured, so the picture and the numbers describe one solid.
/// A region map colours each pixel by the face under it, and a face's tag is
/// what the kernel's own lineage says, so a fillet is coloured for the faces
/// its edge lay between rather than left unclaimed.
///
/// Framing is shared across every view (see `parcad_core::view`), so a feature at
/// a given pixel in the front view is at a comparable pixel in the top view, and
/// two renders of different revisions are comparable too. That is worth more
/// than filling each frame.
///
/// A section is a property of the *request*, not of a view: one plane is cut
/// through the part and every view asked for shows it, each from its own side.
pub fn render(evaluated: &Evaluated, doc: &Doc, spec: &RenderSpec) -> Result<Renders, String> {
    let RenderSpec {
        views,
        size,
        regions,
        materials,
        section,
    } = *spec;

    // The kernel's face number per triangle, from the runs the mesher recorded.
    let mut triangle_faces = vec![parcad_core::render::NO_FACE; evaluated.indices.len() / 3];
    for run in &evaluated.face_runs {
        for t in run.start..run.start + run.count {
            if let Some(slot) = triangle_faces.get_mut(t as usize) {
                *slot = run.face;
            }
        }
    }
    let is_reference_body = |name: &String| evaluated.reference_bodies.contains(name);
    let reference_of_body: Vec<bool> = evaluated.body_names.iter().map(is_reference_body).collect();
    let surface = parcad_core::render::Surface {
        positions: &evaluated.positions,
        normals: &evaluated.normals,
        indices: &evaluated.indices,
        faces: if evaluated.face_runs.is_empty() { &[] } else { &triangle_faces },
        bodies: &evaluated.triangle_bodies,
        reference_bodies: &reference_of_body,
    };
    let bounds = evaluated.bounds;
    // Only a part with reference bodies has anything to say about its frame;
    // every other reply stays as it was.
    let has_references = !evaluated.reference_bodies.is_empty();
    let framed_on: Vec<String> = evaluated.body_names.iter().filter(|name| !is_reference_body(name)).cloned().collect();

    let opts = parcad_core::render::RenderOptions {
        size,
        depth_samples: size,
        section,
        ..Default::default()
    };

    // Every tag the script wrote, and each face's nearest tag, which is the
    // one a pixel is coloured for.
    let names = parcad_occt::drawing::tag_names(doc);
    let owner_of_face = parcad_occt::drawing::owner_of_face(&evaluated.faces, &names);
    // A reference body is drawn in its own blue by the renderer, materials
    // or not.
    let face_colors: Vec<Option<[u8; 3]>> = if materials {
        evaluated
            .faces
            .iter()
            .map(|face| face.material.as_ref().and_then(|m| m.rgb()))
            .collect()
    } else {
        Vec::new()
    };

    views
        .iter()
        .map(|view| {
            let buffer = parcad_core::render::raster(&surface, bounds, *view, &opts)
                .map_err(|e| format!("drawing the {} view: {e:#}", view.name()))?;

            let (image, entries, unclaimed) = if regions {
                let map = parcad_core::tags::regions_by_face(&buffer, &owner_of_face, &names, &opts)
                    .map_err(|e| format!("rendering the {} region map: {e:#}", view.name()))?;

                // Reported as a fraction of visible surface, like every other
                // entry, so the two numbers can be compared without knowing the
                // render size.
                let claimed: usize = map.legend.iter().map(|e| e.pixels).sum();
                let total = (claimed + map.unclaimed_pixels).max(1);
                let regions = map
                    .legend
                    .iter()
                    .map(|e| Region {
                        tag: e.tag.clone(),
                        color: e.color.clone(),
                        pixels: e.pixels,
                        fraction: round_fraction(e.fraction),
                        visible: e.visible,
                    })
                    .collect();

                (
                    map.image,
                    Some(regions),
                    Some(round_fraction(map.unclaimed_pixels as f64 / total as f64)),
                )
            } else {
                let shaded = parcad_core::render::shade_view(&buffer, &opts, &face_colors);
                (shaded.downsample(opts.supersample.clamp(1, 4)), None, None)
            };
            // The rule goes on after the downsample so it is drawn at the
            // size it is read at, and only on a shaded view.
            let mut image = image;
            let scale = (!regions).then(|| parcad_core::render::draw_scale(&mut image, bounds));
            let references_out_of_view = has_references.then(|| {
                let drawn = buffer.bodies_drawn();
                evaluated
                    .body_names
                    .iter()
                    .enumerate()
                    .filter(|(i, name)| is_reference_body(name) && !drawn.contains(&(*i as u32)))
                    .map(|(_, name)| name.clone())
                    .collect::<Vec<_>>()
            });

            Ok(Render {
                summary: RenderedView {
                    view: view.name().to_string(),
                    width: image.width,
                    height: image.height,
                    axes: axes_of(*view),
                    regions: entries,
                    unclaimed_fraction: unclaimed,
                    section: buffer.cut_plane.map(|cut| SectionCut {
                        axis: cut.axis.name().to_string(),
                        at_mm: round_mm(cut.at_mm),
                        keep: cut.keep.name().to_string(),
                        cut_fraction: round_fraction(buffer.cut_fraction()),
                    }),
                    scale_mm: scale.as_ref().map(|bar| round_mm(bar.mm)),
                    scale_px: scale.as_ref().map(|bar| bar.px),
                    framed_on: has_references.then(|| framed_on.clone()),
                    references_out_of_view,
                    framing: has_references.then(|| parcad_evaluation::REFERENCE_FRAMING.to_string()),
                    edge_on: if section.is_some() || regions { None } else { edge_on(*view, bounds) },
                    path: None,
                    url: None,
                    markdown: None,
                },
                image,
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|views| Renders { views })
}

/// A part is flat when its thinnest extent is at most this share of the next.
const FLAT_SHARE: f64 = 0.2;

/// What a view says when it looks across a flat part: a keychain seen from
/// `front` is a 5 mm sliver, and a model asked for it believing `front` was
/// the face (docs/PERCEPTION.md §2 is the same misreading).
fn edge_on(view: parcad_core::view::View, bounds: parcad_core::measure::Aabb) -> Option<String> {
    let size = [bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y, bounds.max.z - bounds.min.z];
    let mut by_size = [0, 1, 2];
    by_size.sort_by(|&a, &b| size[a].total_cmp(&size[b]));
    let [thin, middle, wide] = by_size;
    if !(size[middle] > 0.0 && size[thin] <= FLAT_SHARE * size[middle]) {
        return None;
    }
    let (_, _, looking) = view.axes();
    let looks_along = [looking.x, looking.y, looking.z].iter().position(|c| c.abs() > 0.99)?;
    if looks_along == thin {
        return None;
    }
    let (one, other) = match thin {
        0 => ("left", "right"),
        1 => ("front", "back"),
        _ => ("top", "bottom"),
    };
    Some(format!(
        "this view sees only the {} mm edge of a flat part {} x {} mm across; `{one}` or `{other}` sees its face",
        round_mm(size[thin]),
        round_mm(size[wide]),
        round_mm(size[middle]),
    ))
}

fn axes_of(view: parcad_core::view::View) -> ViewAxes {
    let (right, up, looking) = view.axes();
    ViewAxes {
        looks_along: round_dir([looking.x, looking.y, looking.z]),
        up: round_dir([up.x, up.y, up.z]),
        right: round_dir([right.x, right.y, right.z]),
        summary: view.orientation(),
    }
}

/// One line to measure along.
#[derive(Debug, Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
pub struct RayRequest {
    /// Where the ray starts, in mm.
    pub origin: [f64; 3],
    /// Which way it points. Need not be a unit vector.
    pub direction: [f64; 3],
    /// How far to follow it. Defaults to far enough to cross the whole part
    /// from this origin, which is almost always what was meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_distance: Option<f64>,
}

/// What the probes found.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ProbeReport {
    pub units: String,
    pub points: Vec<PointProbe>,
    pub rays: Vec<RayProbe>,
    /// Rays and points measured and left out of the reply to keep it within
    /// what a model reads well, by their place in the request, and the call
    /// that lists them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlisted_rays: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlisted_points: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
}

/// What a probe found itself in.
///
/// A word and not a boolean, and that is the whole point. `inside: true` asks
/// the reader to supply "inside *what*", and on a part whose function lives in
/// its negative space that is a coin flip — docs/PERCEPTION.md §3 records a
/// model calling `distance_mm: -0.5, inside: true` "inside a void", reasoning
/// impeccably from it, and reporting a manifold's ports as blocked. A value
/// that says `material` cannot be read as `void`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Medium {
    Material,
    Void,
    /// On the boundary itself, to within a tenth of a micron.
    Surface,
}

/// The solid at one point.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PointProbe {
    pub point: [f64; 3],
    /// Whether this point is in solid material, in empty space, or on the
    /// surface between them. The answer to "is there material here", on its
    /// own and in a word.
    pub medium: Medium,
    /// Distance to the nearest surface: negative in material, positive in
    /// void, zero on the surface. Exact — measured to the kernel's surfaces,
    /// at a corner as on a face.
    pub distance_mm: f64,
    /// The point on the surface that distance is measured to.
    pub nearest: [f64; 3],
    /// For a part in several bodies: the body the point is in, or the
    /// nearest one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// What one ray crossed.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RayProbe {
    pub origin: [f64; 3],
    /// Normalised, so the distances below are millimetres along it.
    pub direction: [f64; 3],
    /// The length actually followed — the requested one, or the default this
    /// derived from the part's size.
    pub max_distance_mm: f64,
    /// What the ray was in at its origin.
    pub starts_in: Medium,
    /// What it was in when it ran out of length. `material` means `solid_mm` is
    /// a lower bound: the last run has no far face.
    pub ends_in: Medium,
    pub crossings: Vec<Crossing>,
    /// Total material along the ray.
    pub solid_mm: f64,
    /// The first complete run of material — the wall thickness, for a ray fired
    /// at a wall from outside it. Absent when the ray began inside material,
    /// because that run's near face is behind the origin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_solid_mm: Option<f64>,
}

/// One surface crossing.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Crossing {
    pub distance_mm: f64,
    pub point: [f64; 3],
    /// What the ray passed *into* here. Read down the list and it spells out
    /// the line: material, void, material.
    pub into: Medium,
    /// The tag of the node this face belongs to — the nearest of the names
    /// the kernel's lineage gives the face, the same answer a region map
    /// gives for a pixel. This is what makes a crossing readable rather than
    /// deducible: two voids that meet are one void along the ray, and only
    /// the name says which feature each face bounded.
    ///
    /// `surface_of` and not `tag`, because a bare `tag` gets read as the name of
    /// the *stuff* on the far side. docs/PERCEPTION.md §3 records a model
    /// turning `{"into": "material", "tag": "ports"}` into "crosses into port
    /// material"; it names the surface, and the field name has to say so.
    ///
    /// Absent where no tagged node owns the face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_of: Option<String>,
    /// Every tag the face carries, nearest first, when there is more than
    /// the one `surface_of` names: a blend along the seam of `arm` and `hub`
    /// is part of both.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<String>,
    /// For a part in several bodies: which body's face this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// Measure the part along lines and at points, without drawing anything.
///
/// This is the non-visual answer to the questions a render provokes and cannot
/// settle: how thick is that wall, does the counterbore break through, is there
/// material here. Two crossings on one ray are a thickness, measured.
///
/// Each crossing carries the tag of the surface it is on, where one owns it, so
/// "does this port meet that gallery" is read off the names rather than
/// reconstructed from the distances — down a shared void the distances alone
/// cannot tell the two features apart.
///
/// Measured on the exact solid, in the kernel: a point against its classifier
/// and its surfaces, a line against every face it crosses. A fillet or a
/// chamfer is in what gets measured, and a distance near a corner is the
/// distance.
pub fn probe(
    doc: &Doc,
    points: &[[f64; 3]],
    rays: &[RayRequest],
    budget: Option<std::time::Duration>,
) -> Result<ProbeReport, String> {
    if points.is_empty() && rays.is_empty() {
        return Err(
            "nothing to probe; pass points to test for material, or rays to measure along"
                .to_string(),
        );
    }
    let spec = parcad_occt::Perceive {
        points: points.to_vec(),
        rays: rays
            .iter()
            .map(|r| parcad_occt::RayLine {
                origin: r.origin,
                direction: r.direction,
                max_distance: r.max_distance,
            })
            .collect(),
        thickness: None,
        holes: false,
        motions: Vec::new(),
        mechanism: None,
        motions_within: None,
    };
    let answer = perceive(doc, &spec, budget)?;

    let mut report = ProbeReport {
        units: doc.units.clone(),
        points: answer.points.iter().map(point_probe).collect(),
        rays: answer.rays.iter().map(ray_probe).collect(),
        unlisted_rays: Vec::new(),
        unlisted_points: Vec::new(),
        more: None,
    };
    while !crate::reply_budget::fits(&report) && report.rays.len() + report.points.len() > 1 {
        if report.rays.len() > 1 || report.points.is_empty() {
            report.rays.pop();
            report.unlisted_rays.insert(0, report.rays.len());
        } else {
            report.points.pop();
            report.unlisted_points.insert(0, report.points.len());
        }
    }
    if !report.unlisted_rays.is_empty() || !report.unlisted_points.is_empty() {
        report.more = Some(format!(
            "{} rays and {} points from the end of the request are measured and not listed; probe_part with just those lists them",
            report.unlisted_rays.len(),
            report.unlisted_points.len()
        ));
    }
    Ok(report)
}

fn perceive(
    doc: &Doc,
    spec: &parcad_occt::Perceive,
    budget: Option<std::time::Duration>,
) -> Result<parcad_occt::Perceived, String> {
    let mut opts = kernel_options();
    if let Some(budget) = budget {
        opts.timeout = budget;
    }
    kernel(|| parcad_occt::perceive(doc, spec, &opts).map_err(said))
}

fn medium(inside: bool) -> Medium {
    if inside {
        Medium::Material
    } else {
        Medium::Void
    }
}

fn point_probe(p: &parcad_occt::PointResult) -> PointProbe {
    use parcad_occt::protocol::PointWhere;
    PointProbe {
        point: round_point(p.point),
        medium: match p.state {
            PointWhere::Inside => Medium::Material,
            PointWhere::Outside => Medium::Void,
            PointWhere::OnBoundary => Medium::Surface,
        },
        distance_mm: round_mm(p.distance_mm),
        nearest: round_point(p.nearest),
        body: p.body.clone(),
    }
}

fn ray_probe(r: &parcad_occt::RayResult) -> RayProbe {
    RayProbe {
        origin: round_point(r.origin),
        direction: round_dir(r.direction),
        max_distance_mm: round_mm(r.max_distance),
        starts_in: medium(r.starts_inside),
        ends_in: medium(r.ends_inside),
        crossings: r
            .hits
            .iter()
            .map(|h| Crossing {
                distance_mm: round_mm(h.distance),
                point: round_point(h.point),
                into: medium(h.entering),
                surface_of: h.tags.first().cloned(),
                also_on: h.tags.iter().skip(1).cloned().collect(),
                body: h.body.clone(),
            })
            .collect(),
        solid_mm: round_mm(r.solid_mm),
        first_solid_mm: r.first_solid_mm.map(round_mm),
    }
}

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
    /// The thinnest place found that is not an edge reading — an edge only when
    /// the part has nothing else. Absent only when nothing was measurable,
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
    /// feathers and walls thinnest first, then up to three edges. Without one:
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
const DEFAULT_THICKNESS_SAMPLES: usize = 6000;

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
               every round reads thin beside itself, as kind `edge`",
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

/// Parse view names, naming the alternatives when one is wrong.
pub fn parse_views(names: &[String]) -> Result<Vec<parcad_core::view::View>, String> {
    names
        .iter()
        .map(|name| {
            parcad_core::view::View::parse(name).ok_or_else(|| {
                format!(
                    "unknown view {name:?}; expected one of {}",
                    parcad_core::view::View::ALL.map(|v| v.name()).join(", ")
                )
            })
        })
        .collect()
}

/// Parse a section plane, naming the alternatives when one is wrong.
pub fn parse_section(
    axis: &str,
    at_mm: Option<f64>,
    keep: Option<&str>,
) -> Result<parcad_core::view::Section, String> {
    use parcad_core::view::{Axis, Keep};

    let axis = Axis::parse(axis).ok_or_else(|| {
        format!(
            "unknown section axis {axis:?}; expected one of {}",
            Axis::ALL.map(|a| a.name()).join(", ")
        )
    })?;
    let keep = keep
        .map(|k| {
            Keep::parse(k).ok_or_else(|| {
                format!("unknown section side {k:?}; expected \"below\" or \"above\"")
            })
        })
        .transpose()?;

    Ok(parcad_core::view::Section { axis, at_mm, keep })
}

/// An exported file, held in memory rather than written.
///
/// The desktop writes these bytes to a path the user picked; the browser
/// receives them as a download. Producing bytes rather than a path is what lets
/// the HTTP transport refuse to accept a filesystem destination at all — see
/// `http::export`.
pub struct Export {
    pub bytes: Vec<u8>,
    pub filename: &'static str,
    pub content_type: &'static str,
    /// What was written, measured off the same build the bytes came from.
    pub measured: ExportMeasured,
}

impl Export {
    fn named(filename: &'static str, bytes: Vec<u8>, measured: ExportMeasured) -> Export {
        Export {
            bytes,
            filename,
            content_type: media_type(filename),
            measured,
        }
    }
}

/// The media type a file's extension names, which a client saves it by.
fn media_type(filename: &str) -> &'static str {
    match filename.rsplit_once('.').map(|(_, extension)| extension) {
        Some("3mf") => "model/3mf",
        Some("stl") => "model/stl",
        Some("step") => "application/step",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

// ------------------------------------------------------------ the export folder
//
// `export_part` and the kept renders land in one folder per account, and a
// name in it is the one handle a caller has: a local user opens the file by its
// path, and a hosted account, whose files are on the server, fetches it back by
// URL — with the bearer that wrote it, or by the signed link the reply carries,
// which a chat client showing a `markdown` line fetches with no token. Both go
// through here, so no caller chooses a location and no account's name reaches
// another's folder.

/// A file kept in the account's export folder, as a reply names it.
pub struct Kept {
    /// Where it is on this machine.
    pub file: PathBuf,
    /// The path as the account sees it: relative to its root on a hosted
    /// server, the path itself for a local user.
    pub path: String,
    /// On a hosted server, a signed link that fetches the file without a
    /// bearer until it expires: `https://<public host>/api/exports/<name>?t=…
    /// &exp=…&sig=…` (`signing.rs`). A local user has the file.
    pub url: Option<String>,
}

impl Kept {
    /// What a client can reach from where it is: the URL on a server, the
    /// path at this machine.
    pub fn reference(&self) -> &str {
        self.url.as_deref().unwrap_or(&self.path)
    }
}

/// Write `bytes` as `name` in the account's export folder. `name` is a plain
/// file name, or one under `renders/`, where the views a reply draws are kept.
///
/// A link is signed over its path alone, so where a reply carries one the
/// export goes under a folder named for its bytes ([`content_folder`]): the
/// link fetches the part it was handed out for until it expires, whatever
/// the account exports under the same name afterwards.
pub fn keep_export(name: &str, bytes: &[u8]) -> Result<Kept, String> {
    let tenant = tenant::current();
    let is_render = name.starts_with("renders/");
    if !is_render {
        export_path(name).map_err(|refused| refused.message())?;
        crate::limits::exported(name, bytes.len())?;
    }
    let name = match &tenant.links {
        Some(_) if !is_render => format!("{}/{name}", content_folder(bytes)),
        _ => name.to_string(),
    };
    let file = export_path(&name).map_err(|refused| refused.message())?;
    let dir = file.parent().ok_or_else(|| format!("{name:?} is under no folder"))?;
    let write = || std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, bytes));
    // The sweep removes a content folder with its last file, which can fall inside the first try.
    write().or_else(|_| write()).map_err(|e| format!("writing {}: {e}", tenant::shown(&file)))?;
    let url = tenant.links.as_ref().map(|links| {
        links.signed(
            &tenant.id,
            &format!("/api/exports/{}", percent_encoded(&name)),
            crate::signing::unix_now(),
        )
    });
    Ok(Kept {
        path: tenant::shown(&file),
        url,
        file,
    })
}

/// A file read back from the account's export folder.
#[derive(Debug)]
pub struct ExportFile {
    pub bytes: Vec<u8>,
    pub filename: String,
    pub content_type: &'static str,
}

/// Why an export could not be read back. Each message names the fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportRefused {
    /// The name is not one `export_part` writes under, for the reason given.
    NotAName { name: String, why: &'static str },
    /// The name is fine and this account has no file of it.
    Missing { name: String },
    /// The file is there and could not be read.
    Unreadable { name: String, error: String },
}

impl ExportRefused {
    pub fn message(&self) -> String {
        match self {
            ExportRefused::NotAName { name, why } => format!(
                "{name:?} is not the name of an export ({why}). A name is what follows \"exports/\" in \
                 an export_part reply's `path` or `url`: one file name such as \"bracket.3mf\", under \
                 the folder the reply put it in, or a render's under \"renders/\"."
            ),
            ExportRefused::Missing { name } => format!(
                "no export named {name:?} exists for this account; export_part writes one, and its \
                 reply says where to fetch it"
            ),
            ExportRefused::Unreadable { name, error } => format!("reading the export {name:?}: {error}"),
        }
    }
}

const NOT_AN_EXPORT_FOLDER: &str = "a folder that is neither renders/ nor one export_part made, or more than one";

/// Read `name` back from the account's export folder, as `export_part` or a
/// reply's `markdown` named it.
pub fn export_file(name: &str) -> Result<ExportFile, ExportRefused> {
    let file = export_path(name)?;
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(_) if !file.is_file() => return Err(ExportRefused::Missing { name: name.to_string() }),
        Err(e) => {
            return Err(ExportRefused::Unreadable {
                name: name.to_string(),
                error: e.to_string(),
            })
        }
    };
    let filename = name.rsplit('/').next().unwrap_or(name).to_string();
    Ok(ExportFile {
        bytes,
        content_type: media_type(&filename),
        filename,
    })
}

/// The folder a linked export is kept under: the first 12 hex digits of the
/// SHA-256 of its bytes, so the same file written twice is one path and a
/// different file never is.
fn content_folder(bytes: &[u8]) -> String {
    sha256_12(bytes)
}

fn is_content_folder(folder: &str) -> bool {
    folder.len() == 12 && folder.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Where `name` lives in the account's export folder: one plain name, or one
/// under exactly `renders/` or a [`content_folder`], each segment held to the
/// rule a project path's segments obey. On a hosted root a link out of the
/// folder is refused too.
fn export_path(name: &str) -> Result<PathBuf, ExportRefused> {
    let refused = |why| ExportRefused::NotAName {
        name: name.to_string(),
        why,
    };
    let (folder, file) = match name.split_once('/') {
        None => (None, name),
        Some((folder, file)) if folder == "renders" || is_content_folder(folder) => (Some(folder), file),
        Some(_) => return Err(refused(NOT_AN_EXPORT_FOLDER)),
    };
    if let Some(why) = crate::projects::not_a_name(file) {
        return Err(refused(why));
    }
    let tenant = tenant::current();
    let mut path = tenant.exports.clone();
    path.extend(folder);
    path.push(file);
    if tenant.mode == Mode::Hosted {
        tenant.confine(&path).map_err(|_| refused("it leaves this account's folder"))?;
    }
    Ok(path)
}

/// `name` as a URL path: every byte outside the unreserved set escaped, the
/// `/` before a render's name kept.
fn percent_encoded(name: &str) -> String {
    use std::fmt::Write;
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => encoded.push(byte as char),
            _ => write!(encoded, "%{byte:02X}").expect("writing to a String"),
        }
    }
    encoded
}

/// Evaluate an intent graph into displayable geometry, with the kernel's time
/// budget chosen by the caller or, when `None`, by `PARCAD_OCCT_TIMEOUT`.
///
/// Body pairs are measured for [`PAIRS_SHARE`] of that budget at most: the
/// ones not reached are named in `measuring`, with the author's checks that
/// read them, and the next evaluate of the same graph carries on from there.
///
/// Errors come back as strings for the UI to show verbatim. They are written to
/// be read by whoever caused them — which increasingly means a model, not a
/// person — so the alternate `{:#}` form is used to keep the whole context chain
/// rather than just the outermost message.
pub fn evaluate(doc: &Doc, budget: Option<std::time::Duration>) -> Result<Evaluated, String> {
    evaluate_naming(doc, budget, &[], MeshFor::Showing)
}

/// [`evaluate`] for a reply that lists the pairs of `bodies` first: the
/// nearest pairs of each of them are measured exactly as well, within what
/// is left of the share of `budget` an evaluate gives pairs. `mesh_for`
/// says whether anything draws or writes the mesh it reads its numbers off.
pub fn evaluate_naming(doc: &Doc, budget: Option<Duration>, bodies: &[String], mesh_for: MeshFor) -> Result<Evaluated, String> {
    let t0 = std::time::Instant::now();
    let mut built = build_exact(doc, budget, false, Needs::Everything, mesh_for)?;
    if !bodies.is_empty() && built.success.pairs_left == 0 {
        let exactly = parcad_evaluation::pairs_exactly(doc, bodies);
        if built.success.pairs_wanted(&exactly) > 0 {
            let mut opts = pair_options(doc);
            if let Some(budget) = budget {
                opts.timeout = budget;
            }
            let within = opts.timeout.mul_f64(pairs_share()).saturating_sub(t0.elapsed());
            opts.exactly = Some(exactly);
            built = more_pairs(doc, built, Some(within), &opts)?;
        }
    }
    judged(doc, &built, budget)
}

/// `built` with its verdicts: the checks unless its pairs are pending, and
/// the print check, each judged now unless the build already has it. Set
/// from what was judged, not read back from the build cache, which other
/// builds can push this one out of while a mechanism is swept.
fn judged(doc: &Doc, built: &Built, budget: Option<Duration>) -> Result<Evaluated, String> {
    let mut evaluated = parcad_evaluation::evaluated(doc, &built.success, built.wall_ms, built.reused)?;
    let pairs = pending_pairs(&built.success);
    let (checks, waiting) = match pairs {
        None => match judged_checks(doc, built, &evaluated.snapshot, budget, MotionTime::of_call(budget))? {
            Some(ChecksNow::Judged(report)) => (Some(report), None),
            Some(ChecksNow::Waiting(pending)) => (None, Some(pending)),
            None => (None, None),
        },
        Some(_) => (None, (!doc.checks.is_empty()).then(parcad_evaluation::Pending::checks)),
    };
    let print_check = judged_print_check(doc, built, &evaluated.snapshot, budget)?;
    let snapshot = &mut evaluated.snapshot;
    snapshot.verdicts.checks = checks;
    snapshot.verdicts.brief = brief_of(doc, snapshot);
    snapshot.verdicts.print_check = print_check;
    evaluated.measuring = pairs.into_iter().chain(waiting).collect();
    Ok(evaluated)
}

/// [`evaluate`] for a window, which draws the part as soon as it is meshed:
/// the exact volume and area, the tag extents, the body pairs, the author's
/// checks and the print check are in the snapshot only if this build already
/// has them, and `measuring` names the rest for [`measure_next`] to fill in
/// while the part is on screen.
pub fn evaluate_first(doc: &Doc, budget: Option<Duration>) -> Result<Evaluated, String> {
    evaluate_first_for(doc, budget, MeshFor::Showing)
}

fn evaluate_first_for(doc: &Doc, budget: Option<Duration>, mesh_for: MeshFor) -> Result<Evaluated, String> {
    let built = build_exact(doc, budget, false, Needs::Drawing, mesh_for)?;
    let mut evaluated = parcad_evaluation::evaluated(doc, &built.success, built.wall_ms, built.reused)?;
    evaluated.measuring = with_known_verdicts(doc, &built, &mut evaluated.snapshot, pending_pairs(&built.success));
    Ok(evaluated)
}

/// The part meshed and every face and edge of it described, and nothing
/// measured beyond that: what two builds of it are compared by.
pub fn evaluate_shapes(doc: &Doc, budget: Duration) -> Result<Evaluated, String> {
    evaluate_first_for(doc, Some(budget), MeshFor::Overview)
}

/// What the chat viewer, which draws the part and plays its motions, needs:
/// the drawing, as soon as there is one, and the rest only for a part with a
/// motion check, whose slider and fail marks read the judged checks. Its mesh
/// is an overview: the part is framed whole, as a view is.
pub fn evaluate_to_view(doc: &Doc, budget: Duration) -> Result<Evaluated, String> {
    let moving = |check: &parcad_core::checks::Check| {
        check.turns.is_some() || check.slides.is_some() || check.moves.is_some() || check.pushes.is_some()
    };
    if doc.checks.iter().any(moving) {
        return evaluate_naming(doc, Some(budget), &[], MeshFor::Overview);
    }
    evaluate_first_for(doc, Some(budget), MeshFor::Overview)
}

/// One more of what [`evaluate_first`] left to measure, and the snapshot as
/// far as it is now measured.
#[derive(Serialize)]
pub struct Measuring {
    pub snapshot: EvaluationSnapshot,
    /// What is still left; empty once the snapshot is what [`evaluate`] returns.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub measuring: Vec<parcad_evaluation::Pending>,
    /// What this step took.
    pub ms: u64,
}

/// How long one [`measure_next`] measures body pairs before it says how far
/// it got: what an edit made meanwhile waits for, at most, before it builds.
const PAIRS_SLICE: Duration = Duration::from_secs(1);

/// The next of what [`evaluate_first`] left: the bodies' exact figures, then
/// body pairs for up to [`PAIRS_SLICE`], then the author's checks, then the
/// print check, each kept with the build. Called until `measuring` is empty,
/// each answer is the snapshot as far as it goes, and the last is what
/// [`evaluate`] returns.
pub fn measure_next(doc: &Doc) -> Result<Measuring, String> {
    let t0 = std::time::Instant::now();
    let mut built = build_exact(doc, None, false, Needs::Drawing, MeshFor::Showing)?;
    let mut pairs = None;
    let stepped = built.success.drawing || built.success.pairs_left > 0;
    if built.success.drawing {
        built = finished(doc, built, parcad_occt::Pairs::Held, &pair_options(doc))?;
        pairs = pending_pairs(&built.success);
    } else if built.success.pairs_left > 0 {
        built = more_pairs(doc, built, Some(PAIRS_SLICE), &pair_options(doc))?;
        pairs = pending_pairs(&built.success);
    }
    let mut snapshot = parcad_evaluation::snapshot(doc, &built.success, built.wall_ms, built.reused)?;
    let mut waiting = None;
    if !stepped {
        if !doc.checks.is_empty() && cached_checks(&built.key).is_none() {
            if let Some(ChecksNow::Waiting(pending)) = judged_checks(doc, &built, &snapshot, None, MotionTime::for_window())? {
                if let Some(seconds) = pending.needs_more_than_s {
                    return Err(format!(
                        "the part's checks were not judged: one motion pair takes longer than {seconds} s, the most \
                         this host gives a request, and is swept from its start each time. Narrow that motion's \
                         range, or turn or slide a simpler body for the check"
                    ));
                }
                waiting = Some(pending);
            }
        } else {
            judged_print_check(doc, &built, &snapshot, None)?;
        }
    }
    let mut measuring = with_known_verdicts(doc, &built, &mut snapshot, pairs);
    if let Some(waiting) = waiting {
        if let Some(checks) = measuring.iter_mut().find(|pending| pending.field == "checks") {
            *checks = waiting;
        }
    }
    Ok(Measuring { snapshot, measuring, ms: t0.elapsed().as_millis() as u64 })
}

/// [`measure_next`] for a variant a window is not showing, on a worker apart
/// from the one that holds the part on screen: building it as well, the first
/// time, so every step of it is this one call.
pub fn measure_aside(doc: &Doc) -> Result<Measuring, String> {
    parcad_occt::on_a_worker_aside(|| measure_next(doc))
}

/// The body pairs a build has left to settle, as far as it got.
fn pending_pairs(success: &parcad_occt::Success) -> Option<parcad_evaluation::Pending> {
    let n = success.bodies.len();
    let of = n * n.saturating_sub(1) / 2;
    let left = success.pairs_left;
    (left > 0).then(|| parcad_evaluation::Pending::pairs(of.saturating_sub(left), of))
}

/// The verdicts `built` has been judged for, set on its snapshot, and what
/// is still to measure: the bodies' exact figures and the brief judged on
/// them, the `pairs` left, then the checks that read both, then the print
/// check.
fn with_known_verdicts(
    doc: &Doc,
    built: &Built,
    snapshot: &mut EvaluationSnapshot,
    pairs: Option<parcad_evaluation::Pending>,
) -> Vec<parcad_evaluation::Pending> {
    let drawing = built.success.drawing;
    let mut measuring: Vec<_> = drawing.then(parcad_evaluation::Pending::volume).into_iter().chain(pairs).collect();
    if !doc.checks.is_empty() {
        snapshot.verdicts.checks = cached_checks(&built.key);
        if snapshot.verdicts.checks.is_none() {
            measuring.push(parcad_evaluation::Pending::checks());
        }
    }
    if !drawing {
        snapshot.verdicts.brief = brief_of(doc, snapshot);
    }
    match cached_print_check(&built.key) {
        Some(judged) => snapshot.verdicts.print_check = judged,
        None => measuring.push(parcad_evaluation::Pending::print_check()),
    }
    measuring
}

/// A thickness sweep of the build the worker has just made and keeps, as a
/// `wall` check and the print check each read it, at their own threshold.
fn thickness_sweep(doc: &Doc, budget: Option<Duration>, min: f64, samples: usize) -> Result<parcad_occt::ThicknessResult, String> {
    let spec = parcad_occt::Perceive {
        thickness: Some(parcad_occt::ThicknessSpec {
            max_samples: samples,
            threshold_mm: Some(min),
        }),
        ..Default::default()
    };
    perceive(doc, &spec, budget)?
        .thickness
        .ok_or_else(|| "the kernel measured no thickness for the wall check".to_string())
}

/// The author's checks on a build: judged, or waiting on motion pairs a
/// request's time left, which the next request sweeps.
enum ChecksNow {
    Judged(parcad_evaluation::checks::ChecksReport),
    Waiting(parcad_evaluation::Pending),
}

/// How long a request of motion pairs has: pairs started until `soft`, the
/// first not yet in until nine tenths of `timeout`, when the host stops the
/// worker; so the worker answers first, keeping what it swept.
struct MotionTime {
    timeout: Duration,
    soft: Duration,
}

/// The share of a call's kernel time its motion pairs may start in.
const MOTIONS_SHARE: f64 = 0.75;
/// How long a window's step of motion pairs is, between two status lines.
const MOTIONS_SLICE: Duration = Duration::from_secs(2);

impl MotionTime {
    /// A tool call's: the time it asked for, or the host's default.
    fn of_call(budget: Option<Duration>) -> Self {
        let timeout = budget.unwrap_or_else(|| kernel_options().timeout);
        Self { timeout, soft: timeout.mul_f64(MOTIONS_SHARE) }
    }

    /// A window's step: short, so its status moves, and the most this host
    /// gives a request for the one pair it always finishes.
    fn for_window() -> Self {
        Self { timeout: tenant::current().limits.kernel_timeout_max, soft: MOTIONS_SLICE }
    }

    fn within(&self) -> parcad_occt::protocol::MotionsWithin {
        parcad_occt::protocol::MotionsWithin {
            soft_ms: self.soft.as_millis() as u64,
            hard_ms: self.timeout.mul_f64(0.9).as_millis() as u64,
        }
    }
}

/// The script's own checks on `built`, judged once per build and kept with
/// it: the graph is the key and carries the checks, and a `wall` check is a
/// sweep of the whole part. Its motion pairs are swept within `time`, and
/// kept by the worker when that runs out. `None` when the script carries none.
fn judged_checks(
    doc: &Doc,
    built: &Built,
    snapshot: &EvaluationSnapshot,
    budget: Option<Duration>,
    time: MotionTime,
) -> Result<Option<ChecksNow>, String> {
    if doc.checks.is_empty() {
        return Ok(None);
    }
    if let Some(judged) = cached_checks(&built.key) {
        return Ok(Some(ChecksNow::Judged(judged)));
    }
    let mut at_default = |min: f64| thickness_sweep(doc, budget, min, DEFAULT_THICKNESS_SAMPLES);
    let mut holes = || {
        let spec = parcad_occt::Perceive { holes: true, ..Default::default() };
        Ok(perceive(doc, &spec, budget)?.holes)
    };
    let mut moving = |specs: &[parcad_occt::protocol::MotionSpec], mechanism: Option<&parcad_occt::protocol::MechanismSpec>| {
        let spec = parcad_occt::Perceive {
            motions: specs.to_vec(),
            mechanism: mechanism.cloned(),
            motions_within: Some(time.within()),
            ..Default::default()
        };
        let moved = perceive(doc, &spec, Some(time.timeout))?;
        Ok(match moved.motions_left {
            Some(left) => parcad_evaluation::checks::Moved::Waiting(left),
            None => parcad_evaluation::checks::Moved::Measured { motions: moved.motions, mechanism: moved.mechanism },
        })
    };
    let measures = parcad_evaluation::checks::Measures { wall: &mut at_default, holes: &mut holes, moving: &mut moving };
    match parcad_evaluation::checks::judge(doc, snapshot, measures)? {
        parcad_evaluation::checks::Judged::Done(judged) => {
            keep_checks(&built.key, &judged);
            Ok(Some(ChecksNow::Judged(judged)))
        }
        parcad_evaluation::checks::Judged::Waiting(left) => {
            Ok(Some(ChecksNow::Waiting(parcad_evaluation::Pending::motion_pairs(left, time.timeout.as_secs()))))
        }
    }
}

/// The brief is in every solid reply whether the script carries one or not:
/// with none, its one line is the nudge, and a model reads it on the first
/// build of the first turn rather than in the turn that says "it's too big".
/// Never a door — a part is over its envelope for most of the time it is
/// designed.
fn brief_of(doc: &Doc, snapshot: &EvaluationSnapshot) -> Option<parcad_evaluation::BriefReport> {
    (snapshot.kind != "surface").then(|| match &doc.brief {
        Some(brief) => parcad_evaluation::brief::judge(brief, snapshot.size, snapshot.volume_mm3, &snapshot.prints_on),
        None => parcad_evaluation::BriefReport::none(doc.checks.iter().any(|check| check.size.is_some())),
    })
}

/// The print check, judged beside the author's checks on every build,
/// whether or not anyone asked: docs/NEXT.md, item 1. evaluate_part never
/// refuses over it; the door does. Kept with the build, so asking again
/// costs nothing.
fn judged_print_check(
    doc: &Doc,
    built: &Built,
    snapshot: &EvaluationSnapshot,
    budget: Option<Duration>,
) -> Result<Option<parcad_evaluation::PrintCheck>, String> {
    if let Some(judged) = cached_print_check(&built.key) {
        return Ok(judged);
    }
    let mut for_print = |min: f64, samples: usize| thickness_sweep(doc, budget, min, samples);
    let overhang = &built.success.overhang;
    let pieces = parcad_evaluation::print::pieces(snapshot, &built.success, overhang);
    let angle = parcad_core::brief::OverhangAngle::of(doc.brief.as_ref());
    let mut judged = parcad_evaluation::print::judge(snapshot, angle, overhang, &pieces, &mut for_print)?;
    if let Some(check) = &mut judged {
        check.tricks = parcad_evaluation::print::tricks(doc, &built.success.faces);
    }
    keep_print_check(&built.key, &judged);
    Ok(judged)
}

/// The part's mesh and measurements, for a picture nobody is waiting on.
///
/// Neither build cache is touched — the worker's through `uncached`, the host's
/// by not going through [`build_exact`] — so drawing a folder of thumbnails
/// cannot evict the part being edited. No verdicts either: a thumbnail reads none.
pub fn evaluate_in_background(doc: &Doc) -> Result<Evaluated, String> {
    let t0 = std::time::Instant::now();
    let opts = parcad_occt::Options {
        uncached: true,
        ..pair_options(doc)
    };
    let success = kernel(|| parcad_occt::evaluate(doc, &opts).map_err(said))?;
    let wall_ms = crate::page::kernel_took().unwrap_or_else(|| t0.elapsed()).as_millis() as u64;
    parcad_evaluation::evaluated(doc, &success, wall_ms, false)
}

// --------------------------------------------------------------- the limits

/// The kernel time a call gets and how long its script may run: what the
/// caller asked for, within what its account allows (`tenant::Limits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub kernel: Duration,
    pub script: Duration,
}

/// A caller's `timeout_s` as a [`Budget`]. Absent, the kernel gets the host's
/// default; the script backstop is never below its own and never raises the
/// work budget, which is the script's `scriptBudget`.
pub fn budget(timeout_s: Option<f64>) -> Budget {
    let limits = tenant::current().limits;
    let asked = timeout_s.map_or_else(parcad_occt::default_timeout, |s| Duration::from_secs_f64(s.max(1.0)));
    let kernel = asked.min(limits.kernel_timeout_max);
    Budget {
        kernel,
        script: kernel.max(crate::script::BACKSTOP).min(limits.script_backstop_max),
    }
}

/// The host's cap on builds in flight, `--builds N` on a local `parcad
/// serve`: the worker pool caps nothing, so N concurrent requests are N
/// workers. A hosted server's cap is its accounts' `tenant::Policy`.
pub fn cap_builds(at_once: usize) -> Result<(), String> {
    crate::limits::cap_local_builds(at_once)
}

/// The kernel options a call starts from: the host's default, within the
/// kernel time the account may ask for.
fn kernel_options() -> parcad_occt::Options {
    let mut opts = parcad_occt::Options::default();
    opts.timeout = opts.timeout.min(tenant::current().limits.kernel_timeout_max);
    opts
}

/// [`kernel_options`] for a build of `doc` whose body pairs a snapshot reads:
/// the nearest measured exactly, the rest bounded.
fn pair_options(doc: &Doc) -> parcad_occt::Options {
    parcad_occt::Options { exactly: Some(parcad_evaluation::pairs_exactly(doc, &[])), ..kernel_options() }
}

/// A kernel error as this caller reads it. A timeout's advice is the host's
/// to give, since only the host knows the most this account may ask for: a
/// hosted server caps `timeout_s` without saying so, and the kernel's own
/// message named 600 s there.
fn said(e: parcad_occt::OcctError) -> String {
    let parcad_occt::OcctError::TimedOut { stage, seconds } = &e else {
        return format!("{e}");
    };
    let tenant = tenant::current();
    let most = tenant.limits.kernel_timeout_max.as_secs();
    let stopped = format!("the geometry kernel was still {stage} after {seconds}s and was stopped");
    match tenant.mode {
        Mode::Hosted if *seconds < most => format!(
            "{stopped}. This server allows a build up to {most}s: pass timeout_s: {most} and call again, or, from a \
             tool without timeout_s, build the part first with evaluate_part and timeout_s: {most}, whose build \
             the other tools reuse"
        ),
        Mode::Hosted => format!(
            "{stopped}: {most}s is the most this server gives one build, and timeout_s cannot raise it. Make the part \
             lighter to build — fewer or simpler features, fewer bodies at once — or build it with parcad on your \
             own machine (brew install parcad), where timeout_s goes up to {}",
            crate::limits::Limits::local().kernel_timeout_max.as_secs()
        ),
        _ if *seconds < most => format!("{e}"),
        _ => format!(
            "{stopped}: {most}s is the most timeout_s allows. A build this slow is usually one fillet or boolean \
             the kernel cannot finish: simplify the feature it was on"
        ),
    }
}

/// Run `work`, which calls the kernel. On a hosted server the call it is part
/// of already holds its build slots, from its script through its render
/// (`limits.rs`), and a kernel call outside one is a route that skipped
/// admission. A local host waits, in order, for its own cap if it has one.
fn kernel<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let tenant = tenant::current();
    if tenant.mode == Mode::Hosted {
        if !crate::limits::current().is_some_and(|call| call.builds()) {
            return Err("this route reached the kernel without a build slot, which is a bug in parcad: \
                        the route must be admitted as a build (limits::BUILD_TOOLS, http::admitted)"
                .to_string());
        }
        crate::limits::kernel_ran();
        return work();
    }
    let Some(host) = crate::limits::local_builds() else {
        return work();
    };
    let patience = tenant.limits.kernel_timeout_max;
    let Some(_slot) = host.take_blocking(patience) else {
        return Err(format!(
            "the server is at its cap of {} builds at once; wait for one to finish, or lower timeout_s",
            host.cap().unwrap_or(0)
        ));
    };
    work()
}

// ------------------------------------------------------------------ the door
//
// What stands between a built part and a file. Every verdict a build carries
// is judged on the way to `export_part`, `save_project` and a writing
// `edit_part`, and a failing one refuses the write unless the caller gives a
// reason. One door, with a slot per verdict: today the author's `checks`;
// `print_check` (docs/NEXT.md, item 1) slots in beside it without a second
// argument or a second refusal. evaluate_part never refuses over any of
// them: a model exploring a change needs the picture of the part that failed.

/// Every verdict a build carries, read off its snapshot: the author's
/// `checks` and the `print_check`, in the one slot each, and what the build
/// has not measured yet that one of them reads.
#[derive(Debug, Clone, Default)]
pub struct Door {
    pub verdicts: parcad_evaluation::Verdicts,
    pub measuring: Vec<parcad_evaluation::Pending>,
}

impl Door {
    pub fn of(evaluated: &Evaluated) -> Self {
        Self { verdicts: evaluated.snapshot.verdicts.clone().unlit(), measuring: evaluated.measuring.clone() }
    }

    /// Why `action` cannot judge the part yet: a verdict it stands on waits
    /// for body pairs this build has not measured, which another call adds to.
    fn unjudged(&self, action: &str) -> Option<String> {
        let waiting = |field: &str| self.measuring.iter().any(|pending| pending.field == field);
        if self.not_measured().is_some() || (!waiting("checks") && !waiting("print_check")) {
            return None;
        }
        let motions = self.measuring.iter().find(|pending| pending.field == "checks" && pending.done.is_some());
        if let Some(motions) = motions {
            let (done, of) = (motions.done.unwrap_or(0), motions.of.unwrap_or(0));
            return Some(match motions.needs_more_than_s {
                Some(seconds) => format!(
                    "{action} refused: the part's own checks are not judged yet: {done} of the {of} motion pairs they \
                     sweep are in, and the next takes longer than this call's {seconds} s. Build the part with \
                     evaluate_part and a larger timeout_s, then call {action} again."
                ),
                None => format!(
                    "{action} refused: the part's own checks are not judged yet: {done} of the {of} motion pairs they \
                     sweep were in within this call's time. Call {action} again with the same arguments: each call \
                     sweeps more pairs and keeps them, and the checks are judged once every pair is in."
                ),
            });
        }
        let pairs = self.measuring.iter().find(|pending| pending.field == "between_bodies");
        let so_far = match pairs.and_then(|p| p.done.zip(p.of)) {
            Some((done, of)) => format!(", and {done} of its {of} body pairs were measured in this call's time"),
            None => String::new(),
        };
        Some(format!(
            "{action} refused: the part's own checks are not judged yet: they read the body pairs{so_far}. \
             Call {action} again with the same arguments: each call measures more pairs and keeps them, \
             and the checks are judged once every pair is in."
        ))
    }

    /// What no call of this host's can judge, where the part is that: one
    /// motion pair needs more time than it gives any, and is swept from its
    /// start each time. Not a failure and never a pass, so it is said and not counted.
    pub fn not_measured(&self) -> Option<String> {
        let motions = self.measuring.iter().find(|pending| pending.field == "checks")?;
        let seconds = motions.needs_more_than_s.filter(|&seconds| all_a_call_has(Duration::from_secs(seconds)))?;
        Some(format!(
            "the part's own checks: {} of the {} motion pairs they sweep are in, and the next takes more than {seconds} s, all this host gives a call",
            motions.done.unwrap_or(0),
            motions.of.unwrap_or(0)
        ))
    }

    /// Each verdict that fails, as one sentence naming the check and what
    /// was measured, or the print finding and where.
    pub fn failing(&self) -> Vec<String> {
        self.verdicts.failing()
    }

    /// Whether `action` may write: nothing fails, or `allow_failing` gives a
    /// reason, which is returned to be echoed in the reply. A refusal names
    /// every failing verdict with its measurement and the one argument that
    /// opens the door for both. The same argument opens it over what this host
    /// cannot measure, which would otherwise shut it for good.
    pub fn pass(&self, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
        if let Some(unjudged) = self.unjudged(action) {
            return Err(unjudged);
        }
        // The brief is a verdict but never a door: a part over its envelope still saves.
        pass_or_refuse(self.named_failures(), self.not_measured().into_iter().collect(), allow_failing, action)
    }

    /// Each verdict that shuts the door, named with what was measured.
    pub fn named_failures(&self) -> Vec<String> {
        let mut named = Vec::new();
        if let Some(checks) = self.verdicts.checks.as_ref().filter(|c| c.failing()) {
            let count = checks.failed.len();
            let fail = if count == 1 { "check fails" } else { "checks fail" };
            let sentences: Vec<String> = checks.failed.iter().map(|f| f.sentence()).collect();
            named.push(format!("{count} of the part's own {fail} — {}", sentences.join("; ")));
        }
        if let Some(print) = self.verdicts.print_check.as_ref().filter(|p| !p.failed.is_empty()) {
            let sentences: Vec<String> = print.failed.iter().map(|f| f.what.clone()).collect();
            // The floor is the rule behind a thin finding; a part in pieces has none.
            let floor = if print.failed[0].kind == "thin" { format!(", nothing prints under {} mm", print.floor_mm) } else { String::new() };
            named.push(format!("print_check fails{floor} — {}", sentences.join("; ")));
        }
        named
    }
}

/// What a write went through the door with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passed {
    /// The user's reason, where something had to be accepted.
    pub allow_failing: Option<String>,
    /// What was accepted unmeasured, which the reply says in those words.
    pub not_measured: Vec<String>,
}

/// Whether `budget` is about all the kernel time this host gives any call, so
/// what did not finish in it will not finish here.
pub fn all_a_call_has(budget: Duration) -> bool {
    budget >= tenant::current().limits.kernel_timeout_max.mul_f64(0.9)
}

/// Whether `action` may write over `failures` and what is `not_measured`:
/// there is neither, or `allow_failing` gives the user's reason, which is
/// returned to be kept.
pub(crate) fn pass_or_refuse(failures: Vec<String>, not_measured: Vec<String>, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
    if failures.is_empty() && not_measured.is_empty() {
        return Ok(Passed::default());
    }
    if let Some(reason) = allow_failing.map(str::trim).filter(|r| !r.is_empty()) {
        return Ok(Passed { allow_failing: Some(reason.to_string()), not_measured });
    }
    let unmeasured = format!("not measured, so neither passed nor failed: {}", not_measured.join("; "));
    if failures.is_empty() {
        return Err(format!(
            "{action} refused: {unmeasured}. Calling again gets no further: narrow the range of the motion it stops at, \
             or turn or slide a simpler body for the check. Writing it unmeasured is the user's decision, not yours: \
             tell them what was not measured, and pass allow_failing only with the reason they give you."
        ));
    }
    // Phrased so a model reads it as a question for the user: told only how to
    // open the door, three models on the competitor bench wrote their own reason.
    let mut named = failures;
    if !not_measured.is_empty() {
        named.push(unmeasured);
    }
    Err(format!(
        "{action} refused: {}. Fix the part and call again. Writing it anyway is the user's \
         decision, not yours: tell them what fails, and pass allow_failing only with the reason \
         they give you.",
        named.join("; and ")
    ))
}

// ------------------------------------------------------------- build cache

/// One exact build of a graph, as the worker returned it.
struct Build {
    key: String,
    success: std::sync::Arc<parcad_occt::Success>,
    /// The print check, once a build has been judged: the sweep is the same
    /// every time for one build, and in a browser tab each sweep is a pause.
    print_check: Option<Option<parcad_evaluation::PrintCheck>>,
    /// The script's own checks, once judged on this build.
    checks: Option<parcad_evaluation::checks::ChecksReport>,
    /// The STEP file, once something has asked for it.
    step: Option<std::sync::Arc<Vec<u8>>>,
    wall_ms: u64,
}

/// Recent builds, newest first. A model's turn is evaluate, then render or
/// export or set_script, and the window then evaluates the same graph again:
/// every one of those was a fresh worker, and on a figurine each was most of
/// the 20 s budget. Keyed by the tenant and the whole serialised graph, so a
/// hit is the same part of the same account and never a similar one; failures
/// are not kept, because a timeout is a fact about the machine at the time.
static BUILDS: std::sync::LazyLock<Builds> = std::sync::LazyLock::new(Default::default);

type Builds = std::sync::Mutex<std::collections::VecDeque<Build>>;

/// Builds kept: a handful of graphs, a few megabytes of mesh each.
const BUILDS_KEPT: usize = 8;

/// `work` on the cache the current tenant's builds are kept in: the process's,
/// or the one a test took for its tenants (`tests::own_build_cache`).
fn with_builds<T>(work: impl FnOnce(&mut std::collections::VecDeque<Build>) -> T) -> T {
    #[cfg(test)]
    if let Some(own) = tests::own_builds() {
        return work(&mut own.lock().unwrap_or_else(|e| e.into_inner()));
    }
    work(&mut BUILDS.lock().unwrap_or_else(|e| e.into_inner()))
}

struct Built {
    key: String,
    success: std::sync::Arc<parcad_occt::Success>,
    step: Option<std::sync::Arc<Vec<u8>>>,
    wall_ms: u64,
    reused: bool,
}

/// The print check kept with a build, if it has been judged.
fn cached_print_check(key: &str) -> Option<Option<parcad_evaluation::PrintCheck>> {
    with_builds(|builds| builds.iter().find(|b| b.key == key).and_then(|b| b.print_check.clone()))
}

fn keep_print_check(key: &str, print_check: &Option<parcad_evaluation::PrintCheck>) {
    with_builds(|builds| {
        if let Some(build) = builds.iter_mut().find(|b| b.key == key) {
            build.print_check = Some(print_check.clone());
        }
    })
}

/// The script's checks as judged on a build, if they have been.
fn cached_checks(key: &str) -> Option<parcad_evaluation::checks::ChecksReport> {
    with_builds(|builds| builds.iter().find(|b| b.key == key).and_then(|b| b.checks.clone()))
}

fn keep_checks(key: &str, checks: &parcad_evaluation::checks::ChecksReport) {
    with_builds(|builds| {
        if let Some(build) = builds.iter_mut().find(|b| b.key == key) {
            build.checks = Some(checks.clone());
        }
    })
}

/// How much of a build a caller reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Needs {
    /// The mesh, its edges and faces: what a window draws first.
    Drawing,
    /// All of it: what a reply, an export and the door read.
    Everything,
}

/// The build of `doc`, kept or made, measured as far as `needs` says, its
/// mesh as fine as `mesh_for` says. A kept build a window drew first is
/// finished on the worker that holds it; a kept build meshed only for
/// measuring is meshed again, finer, where its mesh will be shown.
fn build_exact(
    doc: &Doc,
    budget: Option<std::time::Duration>,
    want_step: bool,
    needs: Needs,
    mesh_for: MeshFor,
) -> Result<Built, String> {
    let graph = serde_json::to_string(doc).map_err(|e| format!("encoding the graph: {e}"))?;
    let key = crate::tenant::key(&graph);
    let shown = parcad_occt::Options::default().deflection;
    let fine_enough = |success: &parcad_occt::Success| mesh_for == MeshFor::Overview || success.deflection_mm <= shown;
    let hit = with_builds(|builds| {
        let i = builds
            .iter()
            .position(|b| b.key == key && (b.step.is_some() || !want_step) && fine_enough(&b.success))?;
        let hit = builds.remove(i).expect("the index was just found");
        let built = Built {
            key: key.clone(),
            success: hit.success.clone(),
            step: hit.step.clone(),
            wall_ms: hit.wall_ms,
            reused: true,
        };
        builds.push_front(hit);
        Some(built)
    });
    let mut opts = pair_options(doc);
    if let Some(budget) = budget {
        opts.timeout = budget;
    }
    opts.mesh_for = mesh_for;
    let pairs_within = opts.timeout.mul_f64(pairs_share());
    if let Some(built) = hit {
        crate::limits::build_reused();
        if needs == Needs::Everything && built.success.drawing {
            return finished(doc, built, parcad_occt::Pairs::Within(pairs_within.as_millis() as u64), &opts);
        }
        if needs == Needs::Everything && built.success.pairs_left > 0 {
            return more_pairs(doc, built, Some(pairs_within), &opts);
        }
        return Ok(built);
    }

    let t0 = std::time::Instant::now();
    if needs == Needs::Drawing && !want_step {
        opts.drawing = true;
        opts.pairs = parcad_occt::Pairs::Held;
    } else {
        opts.pairs = parcad_occt::Pairs::Within(pairs_within.as_millis() as u64);
    }
    let (success, step) = kernel(|| {
        if want_step {
            let mut success = None;
            let bytes = with_scratch_file("step", |path| {
                opts.step_path = Some(path.to_path_buf());
                success = Some(parcad_occt::evaluate(doc, &opts).map_err(said)?);
                Ok(())
            })?;
            Ok((success.expect("the export ran"), Some(std::sync::Arc::new(bytes))))
        } else {
            Ok((parcad_occt::evaluate(doc, &opts).map_err(said)?, None))
        }
    })?;
    let wall_ms = crate::page::kernel_took().unwrap_or_else(|| t0.elapsed()).as_millis() as u64;

    let success = std::sync::Arc::new(success);
    with_builds(|builds| {
        builds.retain(|b| b.key != key);
        builds.push_front(Build {
            key: key.clone(),
            success: success.clone(),
            print_check: None,
            checks: None,
            step: step.clone(),
            wall_ms,
        });
        builds.truncate(BUILDS_KEPT);
    });
    Ok(Built {
        key,
        success,
        step,
        wall_ms,
        reused: false,
    })
}

/// How much of a kernel budget an evaluate spends starting body pairs; the
/// rest is for the pair under way when it runs out, and the reply. A 24-body
/// part's 276 pairs were two thirds of its kernel time, and a worker stopped
/// mid-pair at the budget loses every pair it had measured.
const PAIRS_SHARE: f64 = 0.75;

fn pairs_share() -> f64 {
    #[cfg(test)]
    if let Some(share) = tests::PAIRS_SHARE_HERE.get() {
        return share;
    }
    PAIRS_SHARE
}

/// `built` with the body pairs one more request measures, starting none but
/// the first `within` after it arrives and none `built` already holds, kept
/// so for the next caller: a worker that lost the part carries on from them.
fn more_pairs(doc: &Doc, built: Built, within: Option<Duration>, opts: &parcad_occt::Options) -> Result<Built, String> {
    let known = built.success.pairs_held();
    let fitted = kernel(|| parcad_occt::fit_pairs(doc, within, known, opts).map_err(said))?;
    let success = (*built.success).clone().with_pairs_fitted(fitted);
    Ok(replaced(built, success))
}

/// `built`, which a window drew first, measured as an evaluate measures it,
/// with `pairs`: on the worker that drew it nothing is built or meshed again.
fn finished(doc: &Doc, built: Built, pairs: parcad_occt::Pairs, opts: &parcad_occt::Options) -> Result<Built, String> {
    let opts = parcad_occt::Options { pairs, ..opts.clone() };
    let success = kernel(|| parcad_occt::evaluate(doc, &opts).map_err(said))?;
    Ok(replaced(built, success))
}

/// `built` with `success` in place of what it held, kept so for the next caller.
fn replaced(built: Built, success: parcad_occt::Success) -> Built {
    let success = std::sync::Arc::new(success);
    with_builds(|builds| {
        if let Some(build) = builds.iter_mut().find(|b| b.key == built.key) {
            build.success = success.clone();
        }
    });
    Built { success, ..built }
}

/// Resolve a fillet or chamfer's input edges without applying that treatment.
///
/// The editor uses this only for source-to-viewport inspection. It is a second
/// worker request so normal live modelling does not pay for previews nobody is
/// looking at.
pub fn inspect_edge_target(doc: &Doc, node: usize) -> Result<parcad_occt::TargetPreview, String> {
    kernel(|| {
        parcad_occt::inspect_edge_target(doc, node, &kernel_options())
            .map_err(said)
    })
}

/// Produce the current part as STL: the triangles the viewport shows, welded,
/// as binary STL.
///
/// OCCT's own writer used to write the file instead, which wrote ASCII — six
/// times the bytes — and, until the tolerance was passed through, re-meshed
/// every face at a micron on the way.
pub fn export_stl(doc: &Doc, budget: Option<std::time::Duration>) -> Result<Export, String> {
    let built = build_exact(doc, budget, false, Needs::Everything, MeshFor::Showing)?;
    let (bytes, measured) = parcad_evaluation::stl(doc, &built.success, built.reused)?;
    Ok(Export::named("part.stl", bytes, measured))
}

/// Produce the current part as 3MF: the same triangles as [`export_stl`], each
/// named body its own object. `name` names the object of a one-solid part.
pub fn export_3mf(
    doc: &Doc,
    budget: Option<std::time::Duration>,
    name: &str,
    description: Option<&str>,
) -> Result<Export, String> {
    let built = build_exact(doc, budget, false, Needs::Everything, MeshFor::Showing)?;
    let (bytes, measured) = parcad_evaluation::three_mf(doc, &built.success, built.reused, name, description)?;
    Ok(Export::named("part.3mf", bytes, measured))
}

/// What a file written under `allow_failing` says about itself: which verdicts
/// failed, what was not measured, and the user's reason for writing it anyway.
/// `None` for a file with neither.
pub fn written_over(failing: &[String], not_measured: Option<&str>, reason: &str) -> Option<String> {
    let failed = (!failing.is_empty()).then(|| format!("over failing verdicts ({})", failing.join("; ")));
    let unmeasured = not_measured.map(|what| format!("with this not measured ({what})"));
    let over: Vec<String> = failed.into_iter().chain(unmeasured).collect();
    (!over.is_empty()).then(|| format!("ParCAD wrote this {}, because: {reason}", over.join(" and ")))
}

/// `note` in a binary STL's 80-byte header, which carries no geometry: ASCII,
/// cut to fit, and never starting with `solid`, which reads as ASCII STL.
pub fn mark_stl(bytes: &mut [u8], note: &str) {
    if bytes.len() < 84 {
        return;
    }
    let ascii: Vec<u8> = note.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c as u8 } else { b'?' }).collect();
    let header = &mut bytes[..80];
    header.fill(b' ');
    let take = ascii.len().min(80);
    header[..take].copy_from_slice(&ascii[..take]);
}

/// `note` as a comment after a STEP file's `HEADER;`, where Part 21 allows one.
pub fn mark_step(bytes: &mut Vec<u8>, note: &str) {
    let Some(at) = bytes.windows(7).position(|w| w == b"HEADER;") else {
        return;
    };
    let comment = format!("\n/* {} */", note.replace("*/", "* /"));
    let after = at + 7;
    bytes.splice(after..after, comment.into_bytes());
}

/// Produce the current part as STEP, the exact surfaces.
pub fn export_step(doc: &Doc) -> Result<Export, String> {
    export_step_within(doc, None)
}

/// The file carries exact surfaces; the mesh is read only for `measured`.
pub fn export_step_within(doc: &Doc, budget: Option<std::time::Duration>) -> Result<Export, String> {
    let built = build_exact(doc, budget, true, Needs::Everything, MeshFor::Overview)?;
    let bytes = built.step.as_ref().expect("asked for STEP").as_ref().clone();
    if bytes.is_empty() {
        return Err("the step export produced no bytes; the kernel returned without writing a file".into());
    }
    let (report, _) = measure_brep(doc, &built.success)?;

    Ok(Export::named(
        "part.step",
        bytes,
        ExportMeasured::of(&report, &built.success, body_reports(&built.success), None, built.reused),
    ))
}

/// Run a path-writing export into a scratch file and return its bytes.
///
/// The scratch file is removed whether or not the kernel succeeded — a refused
/// fillet still leaves a zero-length file behind otherwise, and a later export
/// that crashes before writing would then quietly return the empty one.
fn with_scratch_file(
    extension: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "parcad-export-{}-{unique}.{extension}",
        std::process::id()
    ));

    let outcome = write(&path).and_then(|()| {
        std::fs::read(&path).map_err(|e| format!("reading the exported {extension}: {e}"))
    });
    let _ = std::fs::remove_file(&path);
    let bytes = outcome?;

    if bytes.is_empty() {
        return Err(format!(
            "the {extension} export produced no bytes; the kernel returned without writing a file"
        ));
    }
    Ok(bytes)
}

/// Whether this request is one account's on a server: a machine with no
/// screen, no editor and no slicer, whose disk is not the account's to read.
/// Every capability hosted mode refuses asks this, and refuses naming what to
/// do instead.
fn hosted() -> bool {
    crate::tenant::current().mode == Mode::Hosted
}

/// Write an export where the desktop asked for it.
pub fn write_export(export: &Export, path: &str) -> Result<String, String> {
    std::fs::write(path, &export.bytes).map_err(|e| format!("writing {path}: {e}"))?;
    Ok(path.to_string())
}

/// Show a written file to the user, in whatever their system calls Finder.
///
/// An export the app cannot point at is an export the user has to go looking
/// for, and "exported bracket.stl" does not say where. Each platform has one
/// command for this and they disagree about everything, including whether the
/// argument is the file or its folder:
///
/// - macOS `open -R` reveals the file with it selected.
/// - Windows `explorer /select,<path>` does the same. It exits non-zero even
///   when it worked, so its status is deliberately not checked.
/// - Linux has no standard for *revealing*, so this opens the containing
///   folder, which every desktop's `xdg-open` does understand.
///
/// A spawned command rather than a Tauri plugin: it is a dozen lines against a
/// dependency, a permission entry and a capability file, and the failure mode
/// worth handling — no file manager at all, as on a headless box — is the same
/// either way. Failing to reveal never fails the export; the file is written
/// and its path has already been reported.
pub fn reveal(path: &str) -> Result<(), String> {
    if hosted() {
        return Err(
            "a hosted parcad has no file manager to show the file in; the reply carries its path"
                .to_string(),
        );
    }
    let file = Path::new(path);
    if !file.exists() {
        return Err(format!("nothing at {path} to show"));
    }

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(file);
        c
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("explorer");
        // No space after the comma, and one argument: `explorer` parses this
        // itself rather than through the usual argument rules.
        c.arg(format!("/select,{}", file.display()));
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(file.parent().unwrap_or(file));
        c
    };

    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not open a file manager for {path}: {e}"))
}

/// The editors this looks for, in the order it tries them: the command each
/// installs on PATH for being handed a file, and the name of its macOS app.
///
/// The order is preference between things the user has actually installed,
/// not a ranking. The app is how a window opened from the Finder finds one: its
/// PATH is launchd's, which has none of these commands on it.
const EDITORS: [(&str, &str); 7] = [
    ("cursor", "Cursor"),
    ("code", "Visual Studio Code"),
    ("code-insiders", "Visual Studio Code - Insiders"),
    ("windsurf", "Windsurf"),
    ("zed", "Zed"),
    ("subl", "Sublime Text"),
    ("mate", "TextMate"),
];

/// Which editor a part's source goes to. See [`open_in_editor`] for the order.
enum Choice {
    /// `PARCAD_EDITOR`, with whatever arguments it carries.
    Named(String),
    /// One of [`EDITORS`], by its command.
    OnPath { command: &'static str, app: &'static str },
    /// One of [`EDITORS`], by its app bundle; macOS only.
    Bundle(PathBuf),
    /// The platform's text-editor opener.
    Platform,
}

fn choose_editor() -> Choice {
    if let Some(chosen) = std::env::var("PARCAD_EDITOR").ok().filter(|e| !e.trim().is_empty()) {
        return Choice::Named(chosen);
    }
    if let Some((command, app)) = EDITORS.iter().find(|(command, _)| on_path(command)) {
        return Choice::OnPath { command, app };
    }
    if let Some(bundle) = EDITORS.iter().find_map(|(_, app)| installed_app(app)) {
        return Choice::Bundle(bundle);
    }
    Choice::Platform
}

/// The editor [`open_in_editor`] would hand a file to, as the titlebar shows it.
#[derive(Serialize, Debug)]
pub struct Editor {
    /// The app's name where there is an app, and otherwise the command.
    pub name: String,
    /// The app's own icon as a PNG data URL, where the platform has one to read.
    pub icon: Option<String>,
}

/// Which editor would take a part's source, without opening anything. None
/// where parts are not files, so there is nothing to open.
pub fn editor() -> Option<Editor> {
    if cfg!(target_os = "emscripten") || hosted() {
        return None;
    }
    let (name, bundle) = match choose_editor() {
        Choice::Named(chosen) => {
            let program = chosen.split_whitespace().next().unwrap_or_default().to_string();
            let bundle = app_of_command(&program);
            (bundle.as_deref().map_or(program, app_name), bundle)
        }
        Choice::OnPath { command, app } => {
            (app.to_string(), app_of_command(command).or_else(|| installed_app(app)))
        }
        Choice::Bundle(bundle) => (app_name(&bundle), Some(bundle)),
        Choice::Platform => ("your text editor".to_string(), None),
    };
    Some(Editor { icon: bundle.as_deref().and_then(app_icon), name })
}

/// Open a part's source for editing, and say what opened it.
///
/// **Not the system's handler for the extension**, which is the obvious
/// implementation and the wrong one: `.js` on a developer's machine is
/// routinely registered to a browser (Chrome, on the machine this was written
/// on), and on Windows it is registered to Windows Script Host, which *runs*
/// the file. So the order is the user's own choice, then an editor that is
/// actually installed, then the platform's text-editor opener:
///
/// 1. `PARCAD_EDITOR`, with any arguments it carries — `cursor`, `code -g`.
/// 2. The first of [`EDITORS`] on PATH.
/// 3. On macOS, the first of [`EDITORS`] installed as an app.
/// 4. macOS `open -t`, the default *text* editor; Windows `notepad`; elsewhere
///    `xdg-open`, which is the only opener a desktop is guaranteed to have.
///
/// `$EDITOR` is deliberately not consulted: it usually names a terminal editor,
/// and there is no terminal here to run one in.
pub fn open_in_editor(path: &str) -> Result<String, String> {
    if cfg!(target_os = "emscripten") {
        return Err(format!(
            "{path} is kept in this browser's storage rather than in a file, so there is \
             nothing for an editor to open. The app on your machine keeps every part as a \
             file you can edit anywhere."
        ));
    }
    if hosted() {
        return Err(
            "this part is on a hosted parcad, which has no editor to open it in: read_project \
             returns its text, and the parcad app on your own machine opens a part in yours"
                .to_string(),
        );
    }

    let file = Path::new(path);
    if !file.exists() {
        return Err(format!("nothing at {path} to open"));
    }

    match choose_editor() {
        Choice::Named(chosen) => {
            let mut words = chosen.split_whitespace();
            let program = words.next().expect("a command with a word in it has a first word");
            std::process::Command::new(program)
                .args(words)
                .arg(file)
                .spawn()
                .map(|_| chosen.clone())
                .map_err(|e| {
                    format!(
                        "PARCAD_EDITOR is {chosen:?} and it could not be run ({e}). Set it to \
                         a command on PATH that takes a file — cursor, code, zed, subl — or \
                         unset it and parcad will look for one."
                    )
                })
        }
        Choice::OnPath { command, .. } => std::process::Command::new(command)
            .arg(file)
            .spawn()
            .map(|_| command.to_string())
            .map_err(|e| {
                format!(
                    "{command} is on PATH but could not be run ({e}). Set PARCAD_EDITOR to \
                     the command that opens your editor."
                )
            }),
        Choice::Bundle(bundle) => {
            let status = std::process::Command::new("open")
                .arg("-a")
                .arg(&bundle)
                .arg(file)
                .status()
                .map_err(|e| unopened(path, &format!("open could not be run ({e})")))?;
            if status.success() {
                return Ok(app_name(&bundle));
            }
            Err(unopened(path, &format!("open -a {} exited {status}", bundle.display())))
        }
        Choice::Platform => {
            let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
                // `-t` is the default *text* editor. Plain `open` would use
                // whatever claims `.js`, which is as likely to be a browser.
                ("open", &["-t"])
            } else if cfg!(target_os = "windows") {
                ("notepad", &[])
            } else {
                ("xdg-open", &[])
            };
            let status = std::process::Command::new(program)
                .args(args)
                .arg(file)
                .status()
                .map_err(|e| unopened(path, &format!("{program} could not be run ({e})")))?;
            if status.success() {
                return Ok(format!("{program} {}", args.join(" ")).trim().to_string());
            }
            Err(unopened(path, &format!("{program} exited {status}")))
        }
    }
}

fn unopened(path: &str, why: &str) -> String {
    format!(
        "could not open {path} for editing: {why}. Set PARCAD_EDITOR to the command that runs \
         your editor — cursor, code, zed, subl — or install one of those on PATH."
    )
}

/// Where a bare command name would run from: an executable file under PATH.
fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|file| file.is_file())
}

fn on_path(name: &str) -> bool {
    which(name).is_some()
}

/// The app bundle a command belongs to: the `.app` its real path is inside
/// (`/usr/local/bin/code` links into `Visual Studio Code.app`), or the one
/// [`EDITORS`] names for it when the command is a shim that only runs another.
fn app_of_command(program: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let file = if program.contains('/') { Some(PathBuf::from(program)) } else { which(program) };
    file.and_then(|file| file.canonicalize().ok())
        .and_then(|real| {
            real.ancestors()
                .find(|dir| dir.extension().is_some_and(|e| e == "app"))
                .map(Path::to_path_buf)
        })
        .or_else(|| {
            let leaf = Path::new(program).file_name()?.to_str()?;
            let (_, app) = EDITORS.iter().find(|(command, _)| *command == leaf)?;
            installed_app(app)
        })
}

/// `name.app` where macOS installs applications, if it is there.
fn installed_app(name: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = dirs::home_dir().map(|home| home.join("Applications"));
    [Some(PathBuf::from("/Applications")), home]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(format!("{name}.app")))
        .find(|bundle| bundle.is_dir())
}

fn app_name(bundle: &Path) -> String {
    bundle.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().to_string())
}

/// An app's icon, 64 px, as a PNG data URL: the `.icns` its `Info.plist` names,
/// converted by `sips`, which every macOS has.
fn app_icon(bundle: &Path) -> Option<String> {
    use base64::Engine;
    use std::sync::atomic::{AtomicU64, Ordering};
    static CONVERSIONS: AtomicU64 = AtomicU64::new(0);

    let named = std::process::Command::new("plutil")
        .args(["-extract", "CFBundleIconFile", "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    let named = String::from_utf8(named.stdout).ok()?;
    let named = named.trim();
    let icns = bundle.join("Contents/Resources").join(if named.ends_with(".icns") {
        named.to_string()
    } else {
        format!("{named}.icns")
    });

    let png = std::env::temp_dir().join(format!(
        "parcad-editor-icon-{}-{}.png",
        std::process::id(),
        CONVERSIONS.fetch_add(1, Ordering::Relaxed)
    ));
    let converted = std::process::Command::new("sips")
        .args(["-s", "format", "png", "-Z", "64"])
        .arg(&icns)
        .arg("--out")
        .arg(&png)
        .output()
        .is_ok_and(|out| out.status.success());
    let bytes = converted.then(|| std::fs::read(&png).ok()).flatten();
    let _ = std::fs::remove_file(&png);
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes?)
    ))
}

/// Hand a written file to the application the system opens its extension with
/// — for a 3MF, whichever slicer the user installed last claimed it.
///
/// What comes back is only that the system accepted the hand-off. Whether the
/// application then loaded the file is its own business, and a slicer already
/// running is known to drop files handed to it (OrcaSlicer on Windows).
/// Windows' `start` reports nothing either way, and asks the user for an
/// application when none is registered.
pub fn open_in_default_app(path: &str) -> Result<(), String> {
    if hosted() {
        return Err(format!(
            "a hosted parcad has no application to open the file in; it is written at {path} on \
             the server. Fetch it from there, or export from parcad on your own machine, where \
             `open: true` hands it to the slicer"
        ));
    }
    let file = Path::new(path);
    if !file.exists() {
        return Err(format!("nothing at {path} to open"));
    }
    let extension = file.extension().map_or(String::new(), |e| e.to_string_lossy().to_string());

    #[cfg(target_os = "windows")]
    {
        // `start` is a cmd builtin; the empty string is the window title it
        // would otherwise take the quoted path for.
        return std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(file)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not ask Windows to open {path}: {e}"));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let output = std::process::Command::new(program)
            .arg(file)
            .output()
            .map_err(|e| format!("could not run {program} to open {path}: {e}"))?;
        if output.status.success() {
            return Ok(());
        }
        Err(format!(
            "{program} could not open {path} ({}): no application on this machine is set to open .{extension} files. \
             Install a slicer that reads them — Bambu Studio, OrcaSlicer, PrusaSlicer or UltiMaker Cura — \
             or tell the user the path to open by hand",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Measure a foreign STEP export: the reverse of [`export_step`].
///
/// This is how a part authored in another CAD system becomes numbers a
/// recreation can be measured against — solids with exact mass properties,
/// faces with their surface geometry down to B-spline pole grids, boundary
/// loops as ready-to-use polygons. Runs in the isolated kernel worker, because
/// OCCT's reader is OCCT code on a file nobody vetted.
///
/// `keep_faces` false strips the per-face detail and leaves the per-solid
/// summary — volume, area, bounding box, face-type tally — which is the right
/// first look at an unfamiliar file.
pub fn probe_step(path: &str, keep_faces: bool) -> Result<parcad_occt::StepProbe, String> {
    if hosted() {
        return Err(
            "a hosted parcad reads no file from its own disk, so there is nothing here for \
             probe_step_export to open: measure a parcad part with evaluate_part, or run parcad \
             on your own machine (brew install parcad) to probe a STEP file there"
                .to_string(),
        );
    }
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        let example = if cfg!(windows) {
            r"C:\Users\you\exports\part.step"
        } else {
            "/Users/you/exports/part.step"
        };
        return Err(format!(
            "{path:?} is not an absolute path. This tool reads a file from the \
             machine parcad runs on, so give the export's full path, e.g. {example}"
        ));
    }
    if !p.exists() {
        return Err(format!(
            "no file at {path}. Give the absolute path of an existing STEP \
             (.step / .stp) export"
        ));
    }
    let mut probe =
        kernel(|| parcad_occt::probe_step(p, &kernel_options()).map_err(said))?;
    if !keep_faces {
        for solid in &mut probe.solids {
            solid.faces.clear();
        }
    }
    Ok(probe)
}

/// Whether an agent is on the third transport, and what it last did.
///
/// A capability rather than a transport detail, even though it describes the
/// MCP endpoint: both windows ask for it, and they must be told the same thing.
/// The desktop webview cannot reach `/api`, so without this it would be the one
/// place where you *couldn't* see that a model was editing your project folder.
pub fn mcp_status() -> crate::mcp::Status {
    crate::mcp::status()
}

/// What this host can do that its version number does not say, for a client
/// to switch on: a binary built from a branch still carries the last release's
/// number. `/api/health` and the MCP `initialize` reply both carry it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capability {
    /// Whether this process is one server for many accounts, each behind a
    /// bearer, rather than one person's.
    pub hosted: bool,
    /// What this build carries, hosted or not: [`FEATURES`].
    pub features: &'static [&'static str],
    /// Whether this host found a photo renderer (`parcad-photo`) when it started.
    pub photo: bool,
    /// Whether this host serves the MCP Apps 3D viewer (`viewer.html`).
    pub viewer: bool,
    /// Optional build identifier (for example a git SHA injected via
    /// `PARCAD_BUILD_SHA` at compile time).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<&'static str>,
    /// Whether an edge stands in front of this host and can carry a message
    /// to the developer, which the host itself has no network to send.
    #[serde(skip)]
    pub courier: bool,
    /// The page where a hosted account's user opens and edits their parts,
    /// when the operator has named one (`--window URL`): a model is told it.
    #[serde(skip)]
    pub window: Option<&'static str>,
}

/// What hosting added, named once for every transport: accounts rooted in
/// folders of their own, bearer tokens in front of `/mcp` and `/api`, exports
/// fetched back from `/api/exports/<name>`, every `url` a reply carries signed
/// so it fetches without the bearer until it expires, and per-account limits
/// on calls, builds, time, sizes and storage (`limits.rs`), each one a reply
/// saying when to call again or to tell the user.
pub const FEATURES: &[&str] = &["tenants", "bearer-auth", "export-download", "signed-links", "limits"];

pub fn capability(hosted: bool) -> Capability {
    Capability {
        hosted,
        features: FEATURES,
        photo: parcad_photo::available(),
        viewer: false,
        build: option_env!("PARCAD_BUILD_SHA").filter(|sha| !sha.trim().is_empty()),
        courier: false,
        window: None,
    }
}

impl Capability {
    /// The same host behind an edge, or not.
    pub fn with_courier(mut self, courier: bool) -> Capability {
        self.courier = self.hosted && courier;
        self
    }

    /// The same hosted server with a page its accounts' users open their parts in, or without.
    pub fn with_window(mut self, window: Option<&'static str>) -> Capability {
        self.window = window.filter(|_| self.hosted);
        self
    }

    /// Whether this host embeds the MCP Apps viewer (`viewer.html`).
    pub fn with_viewer(mut self, viewer: bool) -> Capability {
        self.viewer = viewer;
        self
    }
}

/// Lay a reference body against a part, given as its graph, and measure the
/// fit: the reference is a script, usually one line, `return box(355.7,
/// 248.1, 16.8).at(...)`. Refuses when it does not build, with its own error.
pub fn check_fit(part: serde_json::Value, reference: &str) -> Result<parcad_occt::FitReport, String> {
    let part = parse_graph(part)?;
    let other = parse_graph(
        crate::script::build_graph(reference)
            .map_err(|e| format!("the reference script: {e}"))?,
    )?;
    kernel(|| {
        parcad_occt::check_fit(&part, &other, &kernel_options())
            .map_err(said)
    })
}

// ------------------------------------------------------------ script sources
//
// A tool's script comes from one of three places — sent whole, read from a
// saved project, or taken off the user's screen — and may then be edited
// before it is built. Resolving that here rather than in each transport is
// what keeps `parcad call`, MCP and a browser tab building the same text for
// the same arguments; docs/ARCHITECTURE.md, "A third caller: MCP".

/// The `project` that names the script on the user's screen.
pub const SESSION: &str = "@session";

/// One replacement in a script.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    /// Text to replace, copied exactly with its spaces and line breaks; it
    /// must appear once.
    pub old: String,
    /// What to put in its place; empty deletes it.
    pub new: String,
}

/// A script a tool is about to build, and where it came from.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// The text to build, with every edit applied.
    pub script: String,
    /// The project it was read from: `None` for a script sent whole,
    /// [`SESSION`] for the screen.
    pub project: Option<String>,
    /// The text before the edits — what `expect_sha256` was checked against,
    /// and what a write replaces.
    pub before: String,
    pub edits_applied: usize,
    /// The edits, numbered from 1, whose `old` matched only once its spacing
    /// and quotes were read loosely.
    pub matched_loosely: Vec<usize>,
    /// The file of the project the edits were made to: `part.js`, or a module
    /// beside it, whose edited text is then in `files`.
    pub file: String,
    /// Files of the project to build with in place of the saved ones: the
    /// module edited, and for [`SESSION`] the modules as the screen holds them.
    pub files: std::collections::BTreeMap<String, String>,
    /// The variant [`Resolved::build`] builds, of those the part declares;
    /// `None` for the one it opens as.
    pub variant: Option<String>,
}

impl Resolved {
    /// This, for a tool that measures one variant at a time.
    pub fn in_variant(mut self, variant: Option<String>) -> Result<Self, String> {
        if variant.as_deref() == Some("all") {
            return Err(
                "this tool measures one variant at a time: name it, and evaluate_part with variant: \"all\" builds and \
                 judges every one"
                    .to_string(),
            );
        }
        self.variant = variant;
        Ok(self)
    }

    /// Run the script, in the variant asked for.
    pub fn build(&self, backstop: Duration) -> Result<crate::script::Script, String> {
        self.build_variant(self.variant.as_deref(), backstop)
    }

    /// Run the script in `variant`, whichever this was resolved for.
    pub fn build_variant(&self, variant: Option<&str>, backstop: Duration) -> Result<crate::script::Script, String> {
        crate::script::build_with(&self.script, self.part().as_deref(), &self.files, variant, backstop).map_err(|e| {
            // About the call and not the script: the sentence, without the line that read it.
            let about_the_call = |line: &&str| line.starts_with("this part has no variant ") || (line.starts_with("variant ") && line.contains(" was asked for, and "));
            e.lines().filter(|_| variant.is_some()).find(about_the_call).map(str::to_string).unwrap_or(e)
        })
    }

    /// The same project as the disk holds it, without the edits or what is on
    /// the screen, and this beside it; refused for a script sent whole, which
    /// is saved nowhere. Every file is read once and given to both, the text
    /// the edits were made to among them, so a save that lands between two
    /// builds cannot pass for a change or hide one.
    pub fn beside_saved(&self) -> Result<(Resolved, Resolved), String> {
        let Some(name) = self.part() else {
            return Err(
                "against: \"saved\" compares a saved part with itself edited, and a `script` is saved nowhere: give \
                 `project`, with the change as `edits`"
                    .to_string(),
            );
        };
        let on_screen = self.project.as_deref() == Some(SESSION);
        let mut disk = std::collections::BTreeMap::new();
        for listed in crate::projects::files(&name)?.into_iter().filter(|listed| listed.file != "part.js") {
            let text = crate::projects::read_file(&name, &listed.file)?;
            disk.insert(listed.file, text);
        }
        let script = if on_screen {
            crate::projects::read(&name)?
        } else if self.file == "part.js" {
            self.before.clone()
        } else {
            disk.insert(self.file.clone(), self.before.clone());
            self.script.clone()
        };
        let edited = Resolved { files: disk.clone().into_iter().chain(self.files.clone()).collect(), ..self.clone() };
        let saved = Resolved { before: script.clone(), script, project: Some(name), edits_applied: 0, matched_loosely: Vec::new(), files: disk, ..self.clone() };
        Ok((saved, edited))
    }

    /// The text the edits were made to: the script, or the module named by `file`.
    pub fn edited(&self) -> &str {
        if self.file == "part.js" {
            &self.script
        } else {
            self.files.get(&self.file).map_or(&self.script, String::as_str)
        }
    }


    /// The saved part this script is — the one on screen for [`SESSION`] —
    /// whose folder its `text(…, { font })` reads from; `None` for a script sent whole.
    pub fn part(&self) -> Option<String> {
        match self.project.as_deref() {
            Some(SESSION) => crate::session::get().name,
            named => named.map(str::to_string),
        }
    }
}

/// The first 12 hex digits of the SHA-256 of a script: how every reply
/// identifies the text it was measured on without carrying it.
pub fn script_sha256(script: &str) -> String {
    sha256_12(script.as_bytes())
}

/// One file of a project in several, as `read_project` outlines it.
#[derive(serde::Serialize, Debug, Clone, schemars::JsonSchema)]
pub struct FileOutline {
    pub file: String,
    pub lines: usize,
    pub chars: usize,
    /// The project's files this one imports.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<String>,
    /// What a module exports, each `signature :line` and the first sentence
    /// of its comment: `mkSlab(i, place) :52 One key's slab.`
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<String>,
    /// `part.js`'s own top-level functions and constants, the same way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declares: Vec<String>,
    /// Names left out of `exports` or `declares` to keep the reply short;
    /// `symbol` reads any of them, and `file` the whole file.
    #[serde(skip_serializing_if = "is_zero")]
    pub unlisted: usize,
    /// Why the file's names could not be read: a syntax error, with its line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A name in an outline, and where its declaration is.
pub struct Located {
    pub file: String,
    pub line: usize,
    pub end: usize,
}

/// How many anchors, or variants, `read_project` lists: a board names a few,
/// and a part that names hundreds in a loop has none written out to list.
const LISTED_NAMES: usize = 24;

/// The frames project `name` names on its shapes by a name written out,
/// `.anchor("usb", frame)`, as `usb :14`, or `usb :3 of lib.js` outside
/// `part.js`; a file that does not parse names none.
pub fn declared_anchors(name: &str) -> Result<Vec<String>, String> {
    declared_names(name, ".anchor(", |syntax| &syntax.anchors)
}

/// The variants project `name` declares with their names written out,
/// `small :12 of params.js`, the same way.
pub fn declared_variants(name: &str) -> Result<Vec<String>, String> {
    declared_names(name, "partParams(", |syntax| &syntax.variants)
}

fn declared_names(
    name: &str,
    written: &str,
    names: impl Fn(&crate::script::FileSyntax) -> &Vec<crate::script::NameDeclared>,
) -> Result<Vec<String>, String> {
    let mut listed = Vec::new();
    for file in crate::projects::files(name)? {
        let text = crate::projects::read_file(name, &file.file)?;
        if !text.contains(written) {
            continue;
        }
        let Ok(syntax) = crate::script::file_syntax(&file.file, &text, file.file != "part.js") else { continue };
        let of = if file.file == "part.js" { String::new() } else { format!(" of {}", file.file) };
        listed.extend(names(&syntax).iter().map(|found| format!("{} :{}{of}", found.name, found.line)));
    }
    listed.truncate(LISTED_NAMES);
    Ok(listed)
}

/// Every file of the project `name`, its imports, and the names it shares,
/// cut to about `budget` characters of names: functions before constants,
/// each file's in its own order.
pub fn outline(name: &str, budget: usize) -> Result<Vec<FileOutline>, String> {
    let mut outlines = Vec::new();
    let mut entries: Vec<(u8, usize, u32, String)> = Vec::new();
    for (index, listed) in crate::projects::files(name)?.into_iter().enumerate() {
        let text = crate::projects::read_file(name, &listed.file)?;
        let is_module = listed.file != "part.js";
        let mut outline = FileOutline {
            file: listed.file.clone(),
            lines: listed.lines,
            chars: text.chars().count(),
            imports: Vec::new(),
            exports: Vec::new(),
            declares: Vec::new(),
            unlisted: 0,
            error: None,
        };
        match crate::script::file_syntax(&listed.file, &text, is_module) {
            Ok(syntax) => {
                let mut imported: Vec<String> = syntax.imports.into_iter().map(|i| i.file).collect();
                imported.dedup();
                outline.imports = imported;
                let names = if is_module { syntax.exports } else { syntax.declarations };
                outline.unlisted = names.len();
                for declared in names {
                    // A function first, written as one or as an arrow kept in a const.
                    let callable = declared.kind == "function" || declared.kind == "class" || declared.signature.starts_with(&format!("{}(", declared.name));
                    let rank = u8::from(!callable);
                    let doc = declared.doc.map(|doc| format!(" {doc}")).unwrap_or_default();
                    entries.push((rank, index, declared.line, format!("{} :{}{doc}", declared.signature, declared.line)));
                }
            }
            Err(error) => outline.error = Some(error),
        }
        outlines.push(outline);
    }
    // Each file in turn, its functions before its constants, so a short
    // budget still names something of every file rather than all of the first.
    entries.sort_by(|a, b| (a.1, a.0, a.2).cmp(&(b.1, b.0, b.2)));
    let mut queues: Vec<std::collections::VecDeque<(u8, usize, u32, String)>> = vec![Default::default(); outlines.len()];
    for entry in entries {
        queues[entry.1].push_back(entry);
    }
    let mut spent = 0;
    let mut kept: Vec<(usize, u32, String)> = Vec::new();
    loop {
        let mut took = false;
        for queue in &mut queues {
            let Some((_, index, line, entry)) = queue.pop_front() else { continue };
            took = true;
            // Quoted and separated in the reply, and escaped where it is not ASCII.
            let cost = serde_json::to_string(&entry).map_or(entry.len(), |quoted| quoted.len()) + 1;
            if spent + cost > budget {
                queue.clear();
                continue;
            }
            spent += cost;
            kept.push((index, line, entry));
        }
        if !took {
            break;
        }
    }
    kept.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    for (index, _, entry) in kept {
        let outline = &mut outlines[index];
        outline.unlisted -= 1;
        if outline.file == "part.js" {
            outline.declares.push(entry);
        } else {
            outline.exports.push(entry);
        }
    }
    Ok(outlines)
}

/// Where the project's module exports `symbol`, or `part.js` declares it.
pub fn locate_symbol(name: &str, symbol: &str) -> Result<Located, String> {
    let mut known = Vec::new();
    for listed in crate::projects::files(name)? {
        let text = crate::projects::read_file(name, &listed.file)?;
        let is_module = listed.file != "part.js";
        let Ok(syntax) = crate::script::file_syntax(&listed.file, &text, is_module) else { continue };
        let names = if is_module { syntax.exports } else { syntax.declarations };
        for declared in names {
            if declared.name == symbol && declared.kind != "from" {
                return Ok(Located { file: listed.file, line: declared.line as usize, end: declared.end as usize });
            }
            known.push(declared.name);
        }
    }
    let near = known.iter().find(|k| k.eq_ignore_ascii_case(symbol)).map(|k| format!("; did you mean {k}?")).unwrap_or_default();
    Err(format!(
        "no file of `{name}` exports or declares {symbol}{near}. read_project with only `name` outlines what each file has"
    ))
}

/// The digest of a project in several files: `part.js` and every module
/// beside it, so a thumbnail or a snapshot keyed to it goes stale when any of
/// them changes. A project of one file keeps its script's own digest.
pub fn project_sha256(script: &str, modules: &std::collections::BTreeMap<String, String>) -> String {
    if modules.is_empty() {
        return script_sha256(script);
    }
    let mut bytes = format!("part.js\0{script}").into_bytes();
    for (file, text) in modules {
        bytes.extend_from_slice(format!("\0{file}\0{text}").as_bytes());
    }
    sha256_12(&bytes)
}

fn sha256_12(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    digest.iter().take(6).map(|byte| format!("{byte:02x}")).collect()
}

/// The file name `export_part` writes under when the caller gives none: the
/// project's, with the variant's after it when one was asked for and the
/// body's when one is written alone. A script sent whole has no name, and is
/// `part`.
pub fn export_name(source: &Resolved, body: Option<&str>, format: &str) -> String {
    let project = source.part();
    let project = project.as_deref().map(|path| {
        let leaf = path.rsplit('/').next().unwrap_or(path);
        leaf.strip_suffix(".parcad").or_else(|| leaf.strip_suffix(".js")).unwrap_or(leaf)
    });
    let stem = [project, source.variant.as_deref(), body].into_iter().flatten().map(as_file_name).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    format!("{}.{format}", if stem.is_empty() { "part" } else { &stem })
}

/// `text` with whatever [`crate::projects::not_a_name`] refuses taken out: a
/// body's name is any object key a script wrote.
fn as_file_name(text: &str) -> String {
    let kept: String = text.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    kept.trim_matches(|c: char| c == '.' || c == '-' || c.is_whitespace()).to_string()
}

/// Which script a tool builds: `script` sent whole, or `project` as saved —
/// [`SESSION`] for the screen — and then `edits`, in order. Refused by name
/// when both or neither is given; `expect` refuses a project whose current
/// text no longer hashes to what the caller last saw.
pub fn resolve_script(
    script: Option<&str>,
    project: Option<&str>,
    edits: &[Edit],
    expect: Option<&str>,
) -> Result<Resolved, String> {
    resolve_file(script, project, None, edits, expect)
}

/// [`resolve_script`], with the edits made to `file` of the project: `part.js`
/// when `None`, or a module beside it, the project built with that module
/// edited in place of the saved one.
pub fn resolve_file(
    script: Option<&str>,
    project: Option<&str>,
    file: Option<&str>,
    edits: &[Edit],
    expect: Option<&str>,
) -> Result<Resolved, String> {
    if let Some(module) = file.filter(|file| *file != "part.js") {
        return resolve_module(script, project, module, edits, expect);
    }
    let mut resolved = resolve_entry(script, project, edits, expect)?;
    if resolved.project.as_deref() == Some(SESSION) {
        resolved.files = crate::session::get().files;
    }
    Ok(resolved)
}

/// The edits made to a module of a saved project, or of the one on screen.
fn resolve_module(
    script: Option<&str>,
    project: Option<&str>,
    module: &str,
    edits: &[Edit],
    expect: Option<&str>,
) -> Result<Resolved, String> {
    let (entry, mut files, before, what) = match (script, project) {
        (Some(_), _) | (None, None) => {
            return Err(format!(
                "`file` names one file of a saved project, {module:?}: give `project` with it (\"@session\" for the \
                 screen), not `script`. read_project lists a project's files."
            ));
        }
        (None, Some(SESSION)) => {
            let on_screen = crate::session::get();
            let Some(name) = on_screen.name.clone() else {
                return Err("nothing is on the user's screen yet, so \"@session\" names no project: open_project one first.".to_string());
            };
            let before = match on_screen.files.get(module) {
                Some(text) => text.clone(),
                None => crate::projects::read_file(&name, module)?,
            };
            (on_screen.script, on_screen.files, before, format!("{module} on screen"))
        }
        (None, Some(name)) => (
            crate::projects::read(name)?,
            std::collections::BTreeMap::new(),
            crate::projects::read_file(name, module)?,
            format!("{module} of `{name}`"),
        ),
    };
    check_expected(&before, expect, &what, project == Some(SESSION))?;
    let (text, matched_loosely) = apply_edits(&before, edits, &what)?;
    crate::limits::script_fits(&text)?;
    files.insert(module.to_string(), text);
    Ok(Resolved {
        script: entry,
        project: project.map(str::to_string),
        before,
        edits_applied: edits.len(),
        matched_loosely,
        file: module.to_string(),
        files,
        variant: None,
    })
}

fn check_expected(before: &str, expect: Option<&str>, what: &str, on_screen: bool) -> Result<(), String> {
    if let Some(expected) = expect {
        let actual = script_sha256(before);
        let expected = expected.trim().to_ascii_lowercase();
        if expected.len() < 12 || !actual.starts_with(&expected[..12]) {
            return Err(format!(
                "{what} is now {actual}, not {expected}: it changed since you last read it, so \
                 these edits may not fit. Read it again ({}) and edit from that text, or leave \
                 `expect_sha256` out to edit whatever is there now.",
                if on_screen { "get_session" } else { "read_project" }
            ));
        }
    }
    Ok(())
}

fn resolve_entry(
    script: Option<&str>,
    project: Option<&str>,
    edits: &[Edit],
    expect: Option<&str>,
) -> Result<Resolved, String> {
    let (before, project, what) = match (script, project) {
        (Some(_), Some(_)) => {
            return Err(
                "give `project` or `script`, not both: `project` builds a saved part as it \
                 stands (\"@session\" for the script on the user's screen) and costs no script \
                 to send; `script` builds the text you send. To change a saved part, keep \
                 `project` and add `edits`."
                    .to_string(),
            );
        }
        (None, None) => {
            return Err(
                "the arguments need `script` or `project`: `project` is a path from \
                 list_projects, or \"@session\" for the script on the user's screen, and \
                 builds that part without sending it; `script` is a whole part. Add `edits` \
                 to build the part with lines changed."
                    .to_string(),
            );
        }
        (Some(script), None) => (script.to_string(), None, "the script sent".to_string()),
        (None, Some(SESSION)) => {
            let on_screen = crate::session::get();
            if on_screen.name.is_none() || on_screen.script.trim().is_empty() {
                return Err(
                    "nothing is on the user's screen yet, so \"@session\" names no script: \
                     open_project a part first, or give `project` its name, or send `script`."
                        .to_string(),
                );
            }
            (on_screen.script, Some(SESSION.to_string()), "the script on screen".to_string())
        }
        (None, Some(name)) => (
            crate::projects::read(name)?,
            Some(name.to_string()),
            format!("`{name}`"),
        ),
    };
    check_expected(&before, expect, &what, project.as_deref() == Some(SESSION))?;
    let (script, matched_loosely) = apply_edits(&before, edits, &what).map_err(|refused| {
        // An edit meant for a module beside part.js: name the file it is in.
        let saved = project.as_deref().filter(|p| *p != SESSION).map(str::to_string).or_else(|| {
            (project.as_deref() == Some(SESSION)).then(|| crate::session::get().name).flatten()
        });
        match saved.and_then(|name| edits_found_in(&name, edits)) {
            Some(file) => format!("{refused} It is in {file}: pass `file: \"{file}\"` with these edits."),
            None => refused,
        }
    })?;
    crate::limits::script_fits(&script)?;
    Ok(Resolved {
        script,
        project,
        before,
        edits_applied: edits.len(),
        matched_loosely,
        file: "part.js".to_string(),
        files: std::collections::BTreeMap::new(),
        variant: None,
    })
}

/// The one module of `project` whose text every edit's `old` is found in, when there is one.
fn edits_found_in(project: &str, edits: &[Edit]) -> Option<String> {
    let modules = crate::projects::modules(project).ok()?;
    let holding: Vec<&String> = modules
        .iter()
        .filter(|(_, text)| edits.iter().all(|edit| text.contains(&edit.old)))
        .map(|(file, _)| file)
        .collect();
    match holding.as_slice() {
        [file] => Some((*file).clone()),
        _ => None,
    }
}

/// Every edit applied in order, each to the text as the previous one left it,
/// and which of them matched only loosely. An `old` found twice or never is
/// refused with the count and where, and nothing is returned: a guess at which
/// occurrence was meant is the kind of approximation this codebase refuses.
///
/// An `old` found nowhere exactly is looked for once more with every run of
/// whitespace read as any run and either quote as either, which is how a
/// model's memory of the text differs from what an earlier edit left
/// (docs/NEXT.md, bench item 9). It applies only where that finds it once.
pub fn apply_edits(text: &str, edits: &[Edit], what: &str) -> Result<(String, Vec<usize>), String> {
    let mut current = text.to_string();
    let mut loosely = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        let nth = index + 1;
        if edit.old.is_empty() {
            return Err(format!("edit {nth}'s `old` is empty; give the text to replace."));
        }
        let found: Vec<std::ops::Range<usize>> =
            current.match_indices(&edit.old).map(|(at, _)| at..at + edit.old.len()).collect();
        let found = if found.is_empty() {
            let loose = loose_matches(&current, &edit.old);
            if loose.len() == 1 {
                loosely.push(nth);
            }
            loose
        } else {
            found
        };
        match found.as_slice() {
            [range] => {
                current.replace_range(range.clone(), &edit.new);
            }
            [] => {
                let nearest = nearest_line(&current, &edit.old)
                    .map(|(line, text)| format!(" The nearest line is {line}: `{text}`."))
                    .unwrap_or_default();
                return Err(format!(
                    "edit {nth}'s `old` appears nowhere in {what}, so nothing was changed.{nearest} Copy \
                     it from the text as the earlier edits left it, and check the earlier edits \
                     did not already remove it."
                ));
            }
            many => {
                let lines: Vec<usize> = many
                    .iter()
                    .take(2)
                    .map(|range| 1 + current[..range.start].matches('\n').count())
                    .collect();
                let first = if lines[0] == lines[1] {
                    format!("twice on line {}", lines[0])
                } else {
                    format!("at lines {} and {}", lines[0], lines[1])
                };
                return Err(format!(
                    "edit {nth}'s `old` appears {} times in {what} (first {first}), so nothing \
                     was changed. Give more of the lines around it so it appears exactly once.",
                    many.len(),
                ));
            }
        }
    }
    Ok((current, loosely))
}

/// `text` with every run of whitespace as one space and `'` as `"`, and the
/// span of `text` each character of that came from.
fn loosened(text: &str) -> (Vec<char>, Vec<std::ops::Range<usize>>) {
    let mut chars = Vec::new();
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if c.is_whitespace() {
            if chars.last() == Some(&' ') {
                spans.last_mut().expect("a span per character").end = end;
                continue;
            }
            chars.push(' ');
        } else {
            chars.push(if c == '\'' { '"' } else { c });
        }
        spans.push(at..end);
    }
    (chars, spans)
}

/// Where `old` occurs in `text` with spacing and quotes read loosely, as spans of `text`.
fn loose_matches(text: &str, old: &str) -> Vec<std::ops::Range<usize>> {
    let (haystack, spans) = loosened(text);
    let (needle, _) = loosened(old);
    if needle.is_empty() || needle.iter().all(|c| *c == ' ') || needle.len() > haystack.len() {
        return Vec::new();
    }
    (0..=haystack.len() - needle.len())
        .filter(|&at| haystack[at..at + needle.len()] == needle[..])
        .map(|at| spans[at].start..spans[at + needle.len() - 1].end)
        .collect()
}

/// The line of `text` sharing the most words with `old`'s longest line, when it
/// shares at least half of them: what a refusal quotes so the next try is a copy.
fn nearest_line(text: &str, old: &str) -> Option<(usize, String)> {
    let words = |line: &str| -> Vec<String> {
        line.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
            .filter(|w| w.len() >= 2)
            .map(str::to_string)
            .collect()
    };
    let wanted = words(old.lines().max_by_key(|l| l.trim().len())?);
    if wanted.is_empty() {
        return None;
    }
    let (line, text, shared) = text
        .lines()
        .enumerate()
        .map(|(at, line)| {
            let have = words(line);
            (at + 1, line.trim(), wanted.iter().filter(|w| have.contains(w)).count())
        })
        .max_by_key(|&(at, _, shared)| (shared, std::cmp::Reverse(at)))?;
    (shared * 2 >= wanted.len() && shared > 0).then(|| (line, text.chars().take(160).collect()))
}

/// Read one of parcad's own documents: the language reference, or the prose the
/// parts themselves cite.
///
/// A capability, not a transport convenience. Which operations exist and which
/// the kernel refuses is a fact about this application, and a caller who has to
/// infer it by reading example parts infers a *subset* — measurably, and in the
/// direction of a worse part.
pub fn read_docs(
    topic: Option<&str>,
    section: Option<&str>,
    detail: bool,
    query: Option<&str>,
) -> Result<crate::docs::Reference, String> {
    match query {
        Some(query) => crate::docs::search(topic, query),
        None => crate::docs::read(topic, section, detail),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A keychain 60 x 94 x 5 mm: `front` is its edge, `top` its face.
    #[test]
    fn a_view_across_a_flat_part_names_the_views_that_see_its_face() {
        use parcad_core::graph::V3;
        use parcad_core::view::View;
        let keychain = parcad_core::measure::Aabb { min: V3 { x: -30.0, y: -47.0, z: -1.6 }, max: V3 { x: 30.0, y: 47.0, z: 3.4 } };
        assert_eq!(
            edge_on(View::Front, keychain).as_deref(),
            Some("this view sees only the 5 mm edge of a flat part 94 x 60 mm across; `top` or `bottom` sees its face")
        );
        assert!(edge_on(View::Right, keychain).is_some());
        assert_eq!(edge_on(View::Top, keychain), None, "the face");
        assert_eq!(edge_on(View::Bottom, keychain), None, "the face from below");
        assert_eq!(edge_on(View::Iso, keychain), None, "iso sees the face too");
        let bracket = parcad_core::measure::Aabb { min: V3 { x: 0.0, y: 0.0, z: 0.0 }, max: V3 { x: 40.0, y: 30.0, z: 20.0 } };
        assert_eq!(edge_on(View::Front, bracket), None, "not flat");
        let standing = parcad_core::measure::Aabb { min: V3 { x: 0.0, y: 0.0, z: 0.0 }, max: V3 { x: 60.0, y: 4.0, z: 90.0 } };
        assert_eq!(edge_on(View::Front, standing), None, "a plate standing up faces front");
        assert!(edge_on(View::Top, standing).unwrap().ends_with("`front` or `back` sees its face"));
        let point = parcad_core::measure::Aabb { min: V3 { x: 1.0, y: 0.0, z: 0.0 }, max: V3 { x: 1.0, y: 0.0, z: 0.0 } };
        assert_eq!(edge_on(View::Front, point), None, "nothing to see an edge of");
    }

    /// A file written over a failing verdict says so itself: three bench
    /// models exported a part print_check refused with a reason they wrote.
    #[test]
    fn a_file_written_over_a_failing_verdict_says_so() {
        let note = written_over(&["a 0.15 mm wall".into()], None, "the user prints a test piece").unwrap();
        assert_eq!(written_over(&[], None, "unneeded"), None, "nothing was written over");
        let unmeasured = written_over(&[], Some("the part's own checks: 3 of 40"), "the user accepts it").unwrap();
        assert_eq!(unmeasured, "ParCAD wrote this with this not measured (the part's own checks: 3 of 40), because: the user accepts it");
        assert_eq!(note, "ParCAD wrote this over failing verdicts (a 0.15 mm wall), because: the user prints a test piece");

        let mut stl = vec![0u8; 84 + 50];
        mark_stl(&mut stl, &format!("{note} — ünïcode and more than eighty characters of it"));
        assert!(stl[..80].is_ascii() && stl.starts_with(b"ParCAD wrote this"), "{:?}", String::from_utf8_lossy(&stl[..80]));
        assert!(!stl.starts_with(b"solid"));
        assert_eq!(&stl[80..], &[0u8; 54][..], "the triangle count and the triangles are untouched");

        let mut step = b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nENDSEC;".to_vec();
        mark_step(&mut step, "a */ inside");
        let text = String::from_utf8(step).unwrap();
        assert_eq!(text, "ISO-10303-21;\nHEADER;\n/* a * / inside */\nFILE_DESCRIPTION(('x'),'2;1');\nENDSEC;");
    }

    thread_local! {
        /// [`super::PAIRS_SHARE`] for the evaluates on this thread, when a test sets it.
        pub(super) static PAIRS_SHARE_HERE: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    }

    /// The build caches tests have taken for tenants of their own, by id.
    static OWN_BUILDS: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<tenant::TenantId, std::sync::Arc<Builds>>>,
    > = std::sync::LazyLock::new(Default::default);

    /// The cache the current tenant's builds go to, when a test took one.
    pub(super) fn own_builds() -> Option<std::sync::Arc<Builds>> {
        OWN_BUILDS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&tenant::current().id)
            .cloned()
    }

    /// A build cache shared by `tenants` and nothing else, for as long as the
    /// guard lives. The process-wide cache keeps eight builds across every
    /// test running beside this one, so a test that asserts a build is reused
    /// asserts it in a cache of its own. The ids must be the test's alone.
    pub(crate) fn own_build_cache(tenants: &[&std::sync::Arc<tenant::Tenant>]) -> OwnBuilds {
        let cache = std::sync::Arc::new(Builds::default());
        let mut own = OWN_BUILDS.lock().unwrap_or_else(|e| e.into_inner());
        for tenant in tenants {
            assert!(
                !own.contains_key(&tenant.id),
                "{} already has a build cache of its own: another test's tenant has this id",
                tenant.id
            );
        }
        for tenant in tenants {
            own.insert(tenant.id.clone(), cache.clone());
        }
        OwnBuilds(tenants.iter().map(|tenant| tenant.id.clone()).collect())
    }

    /// Hands the tenants it was taken for back to the process-wide cache.
    pub(crate) struct OwnBuilds(Vec<tenant::TenantId>);

    impl Drop for OwnBuilds {
        fn drop(&mut self) {
            let mut own = OWN_BUILDS.lock().unwrap_or_else(|e| e.into_inner());
            for id in &self.0 {
                own.remove(id);
            }
        }
    }

    /// A name is one plain file name, or one under `renders/`; a file kept
    /// under it reads back with the type its extension says, and a hosted
    /// account's reply carries a URL signed for that account and that path,
    /// which `markdown` points at. An export a link names sits under the
    /// folder of its bytes, and reads back by the name the reply gave.
    #[test]
    fn an_export_is_kept_by_a_plain_name_and_read_back_by_it() {
        use crate::signing::tests::verified;
        let tenants = crate::tenant::tests::fresh_root("exports");
        let account = crate::tenant::tests::hosted_at("a", &tenants);
        let links = crate::tenant::tests::links();
        let a = Some(account.id.clone());
        crate::tenant::scope(account.clone(), || {
            let kept = keep_export("x.3mf", b"model").unwrap();
            let folder = content_folder(b"model");
            assert_eq!(folder, "9372c470eead", "the first 12 hex digits of the SHA-256 of the bytes");
            assert_eq!(kept.file, account.exports.join(&folder).join("x.3mf"));
            assert_eq!(kept.path, format!(".exports/{folder}/x.3mf"));
            let url = kept.url.as_deref().expect("a hosted reply carries a url");
            assert_eq!(verified(&links, url), (format!("https://cad.example.test/api/exports/{folder}/x.3mf"), a.clone()));
            assert_eq!(kept.reference(), url);
            let render = keep_export("renders/abc-iso.png", b"png").unwrap();
            assert_eq!(render.path, ".exports/renders/abc-iso.png");
            assert_eq!(
                verified(&links, render.url.as_deref().unwrap()),
                ("https://cad.example.test/api/exports/renders/abc-iso.png".to_string(), a.clone())
            );
            let spaced = keep_export("my part (v2).stl", b"stl").unwrap();
            let stl = content_folder(b"stl");
            assert_eq!(
                verified(&links, spaced.url.as_deref().unwrap()),
                (format!("https://cad.example.test/api/exports/{stl}/my%20part%20%28v2%29.stl"), a.clone()),
                "signed over the path as encoded"
            );
            let plain_http = crate::tenant::PublicHost::parse("http://127.0.0.1:4398").unwrap();
            let plain_links = std::sync::Arc::new(crate::signing::tests::links(plain_http));
            let under_test = crate::tenant::Tenant::hosted(crate::tenant::TenantId::new("b").unwrap(), &tenants, &plain_links, &crate::tenant::Policy::hosted());
            std::fs::create_dir_all(&under_test.root).unwrap();
            let kept = crate::tenant::scope(std::sync::Arc::new(under_test), || keep_export("x.3mf", b"model").unwrap());
            assert_eq!(
                verified(&plain_links, kept.url.as_deref().unwrap()),
                (format!("http://127.0.0.1:4398/api/exports/{folder}/x.3mf"), Some(crate::tenant::TenantId::new("b").unwrap())),
                "the url carries the scheme given"
            );

            let read = export_file(&format!("{folder}/x.3mf")).unwrap();
            assert_eq!((read.bytes.as_slice(), read.filename.as_str(), read.content_type), (&b"model"[..], "x.3mf", "model/3mf"));
            let read = export_file("renders/abc-iso.png").unwrap();
            assert_eq!((read.filename.as_str(), read.content_type), ("abc-iso.png", "image/png"));
            assert_eq!(export_file(&format!("{stl}/my part (v2).stl")).unwrap().content_type, "model/stl");
            assert_eq!(export_file("x.3mf").unwrap_err(), ExportRefused::Missing { name: "x.3mf".into() }, "nothing is left where a later export would land on it");
            assert_eq!(export_file("x.step").unwrap_err(), ExportRefused::Missing { name: "x.step".into() });
            assert_eq!(export_file("renders").unwrap_err(), ExportRefused::Missing { name: "renders".into() }, "a folder is no export");
            assert!(ExportRefused::Missing { name: "x.step".into() }.message().contains("export_part writes one"));

            for (name, why) in [
                ("..", "a segment starts with a dot"),
                ("/etc/passwd", NOT_AN_EXPORT_FOLDER),
                ("renders/../x.3mf", "a segment starts with a dot"),
                (".hidden.3mf", "a segment starts with a dot"),
                ("a/b/x.3mf", NOT_AN_EXPORT_FOLDER),
                ("exports/x.3mf", NOT_AN_EXPORT_FOLDER),
                ("9372C470EEAD/x.3mf", NOT_AN_EXPORT_FOLDER),
                ("9372c470eead/renders/x.png", "a segment contains a character that is not part of a name"),
                ("renders/", "it has an empty segment"),
                ("", "it has an empty segment"),
                ("x:y.3mf", "a segment contains a character that is not part of a name"),
                ("x\\y.3mf", "a segment contains a character that is not part of a name"),
            ] {
                let refused = export_file(name).unwrap_err();
                assert_eq!(refused, ExportRefused::NotAName { name: name.into(), why }, "{name:?}");
                assert!(refused.message().contains("what follows \"exports/\" in an export_part reply"), "the rule is named: {}", refused.message());
                assert!(keep_export(name, b"x").is_err(), "{name:?} cannot be written either");
            }
        });
        let local = crate::tenant::tests::local_at(&tenants.join("local"));
        crate::tenant::scope(local.clone(), || {
            let kept = keep_export("x.3mf", b"model").unwrap();
            assert_eq!(kept.path, local.exports.join("x.3mf").to_string_lossy(), "a local user's path is the file");
            assert_eq!(kept.url, None, "and needs no URL");
            assert_eq!(kept.reference(), kept.path);
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// A link handed out for one part fetches that part for as long as it
    /// lasts: a later export under the same name, of another part or of this
    /// one edited, is another file with a link of its own. 0.0.37 wrote every
    /// unnamed export to `part.<format>`, and the first link served the last
    /// part. A local user has no link, and the one path holds the newest file.
    #[test]
    fn a_link_fetches_the_part_it_was_handed_out_for_whatever_is_exported_after() {
        let tenants = crate::tenant::tests::fresh_root("exports");
        let account = crate::tenant::tests::hosted_at("a", &tenants);
        let named_by = |kept: &Kept| kept.path.strip_prefix(".exports/").expect("under the export folder").to_string();
        crate::tenant::scope(account, || {
            let lidded_box = keep_export("part.3mf", b"a lidded box").unwrap();
            let flange = keep_export("part.3mf", b"a flange").unwrap();
            assert_ne!(lidded_box.url, flange.url, "two parts, two links");
            assert_eq!(export_file(&named_by(&lidded_box)).unwrap().bytes, b"a lidded box", "the first link's file is still the first part");
            assert_eq!(export_file(&named_by(&flange)).unwrap().bytes, b"a flange");
            assert_eq!(export_file(&named_by(&flange)).unwrap().filename, "part.3mf", "the folder is no part of the name a download is saved under");

            let again = keep_export("part.3mf", b"a lidded box").unwrap();
            assert_eq!(again.path, lidded_box.path, "the same file exported again is the same path, signed afresh");
        });
        let local = crate::tenant::tests::local_at(&tenants.join("local"));
        crate::tenant::scope(local.clone(), || {
            keep_export("part.3mf", b"a lidded box").unwrap();
            let flange = keep_export("part.3mf", b"a flange").unwrap();
            assert_eq!(flange.file, local.exports.join("part.3mf"));
            assert_eq!(std::fs::read(&flange.file).unwrap(), b"a flange");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// An unnamed export is called after the project, then the one body
    /// written alone, in a form that is always one file name; a script sent
    /// whole has no name.
    /// Edits to a module build the project with it in place of the saved
    /// one; edits meant for a module but sent to part.js name the module.
    #[test]
    fn an_edit_to_a_module_builds_with_it_and_a_misplaced_one_names_its_file() {
        crate::projects::tests::scoped(|_| {
            crate::projects::create("plate", "import { W } from \"./lib.js\";\nreturn box(W, 1, 1);").unwrap();
            crate::projects::write_file("plate", "lib.js", "export const W = 40;\n").unwrap();
            let edit = Edit { old: "W = 40".into(), new: "W = 50".into() };
            let resolved = resolve_file(None, Some("plate"), Some("lib.js"), std::slice::from_ref(&edit), None).unwrap();
            assert_eq!(resolved.file, "lib.js");
            assert_eq!(resolved.edited(), "export const W = 50;\n");
            assert!(resolved.script.starts_with("import { W }"), "the part built is part.js, as saved");
            assert_eq!(resolved.before, "export const W = 40;\n");
            let built = resolved.build(crate::script::BACKSTOP).unwrap();
            assert_eq!(built.graph["nodes"][0]["size"]["x"], 50.0);

            let misplaced = resolve_file(None, Some("plate"), None, &[edit], None).unwrap_err();
            assert!(misplaced.contains("It is in lib.js: pass `file: \"lib.js\"` with these edits."), "{misplaced}");
            let sent = resolve_file(Some("return box(1, 1, 1);"), None, Some("lib.js"), &[], None).unwrap_err();
            assert!(sent.contains("give `project` with it"), "{sent}");
        })
    }

    #[test]
    fn an_unnamed_export_is_called_after_its_project_and_its_body() {
        let from = |project: Option<&str>| Resolved {
            script: String::new(),
            project: project.map(str::to_string),
            before: String::new(),
            edits_applied: 0,
            matched_loosely: Vec::new(),
            file: "part.js".to_string(),
            files: Default::default(),
            variant: None,
        };
        for (project, body, format, name) in [
            (Some("lidded-box"), None, "3mf", "lidded-box.3mf"),
            (Some("Mounts/Wall hook v1.2"), None, "step", "Wall hook v1.2.step"),
            (Some("lidded-box"), Some("lid"), "3mf", "lidded-box-lid.3mf"),
            (Some("flange.parcad"), None, "stl", "flange.stl"),
            (Some("loose.js"), Some("cap"), "stl", "loose-cap.stl"),
            (None, Some("lid"), "3mf", "lid.3mf"),
            (None, None, "3mf", "part.3mf"),
            (None, Some("a/b:c"), "stl", "a-b-c.stl"),
            (None, Some(".."), "stl", "part.stl"),
            (Some("коробка"), Some("крышка"), "3mf", "коробка-крышка.3mf"),
        ] {
            let named = export_name(&from(project), body, format);
            assert_eq!(named, name, "{project:?} {body:?}");
            assert_eq!(crate::projects::not_a_name(&named), None, "{named:?} is one file name");
        }
        let tenants = crate::tenant::tests::fresh_root("exports");
        crate::tenant::scope(crate::tenant::tests::local_at(&tenants), || {
            assert_eq!(export_name(&from(Some(SESSION)), None, "3mf"), "part.3mf", "nothing on screen");
            crate::session::push(Some("Mounts/bracket".into()), "return box(1, 1, 1);".into(), "test".into(), None);
            assert_eq!(export_name(&from(Some(SESSION)), Some("arm"), "3mf"), "bracket-arm.3mf", "the screen's project");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn the_capability_names_what_this_build_carries_once() {
        let local = capability(false);
        let hosted = capability(true);
        let with_viewer = hosted.with_viewer(true);
        assert_eq!(local.features, FEATURES);
        assert!(!local.hosted);
        assert!(hosted.hosted);
        assert_eq!(hosted.photo, parcad_photo::available());
        assert!(!hosted.viewer);
        assert!(with_viewer.viewer);
        let mut expected = serde_json::json!({
            "hosted": true,
            "features": ["tenants", "bearer-auth", "export-download", "signed-links", "limits"],
            "photo": hosted.photo,
            "viewer": true,
        });
        if let Some(build) = hosted.build {
            expected["build"] = serde_json::json!(build);
        }
        assert_eq!(serde_json::to_value(with_viewer).unwrap(), expected);
    }

    /// The door refuses naming every failing check with its measurement and
    /// the argument that opens it; a reason opens it and is handed back; an
    /// empty reason is no reason.
    #[test]
    fn the_door_refuses_a_failing_check_and_a_reason_opens_it() {
        let failed = parcad_evaluation::ChecksReport {
            verdict: "failed",
            passed: 4,
            failed: vec![parcad_evaluation::FailedCheck {
                check: "clear top↔stacks atLeast 0.2".into(),
                measured_mm: Some(0.13),
                measured_mm3: None,
                measured_mm2: None,
                measured: None,
                mismatch: None,
                at: None,
                surface_of: None,
                opposite_surface_of: None,
                why: Some("coins must not bind on the plate".into()),
            }],
            motions: Vec::new(),
            mechanism: Vec::new(),
        };
        let door = Door { verdicts: parcad_evaluation::Verdicts { checks: Some(failed.clone()), brief: None, print_check: None, form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        let refusal = door.pass(None, "export_part").unwrap_err();
        assert_eq!(
            refusal,
            "export_part refused: 1 of the part's own check fails — clear top↔stacks atLeast 0.2 measured \
             0.13 mm (coins must not bind on the plate). Fix the part and call again. Writing it anyway \
             is the user's decision, not yours: tell them what fails, and pass allow_failing only with \
             the reason they give you."
        );
        assert!(door.pass(Some("  "), "save_project").unwrap_err().starts_with("save_project refused"));
        assert_eq!(door.pass(Some("the user accepts the binding"), "save_project").unwrap().allow_failing, Some("the user accepts the binding".into()));
        let passed = parcad_evaluation::ChecksReport { verdict: "passed", passed: 5, failed: Vec::new(), motions: Vec::new(), mechanism: Vec::new() };
        let open = Door { verdicts: parcad_evaluation::Verdicts { checks: Some(passed.clone()), brief: None, print_check: None, form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        assert_eq!(open.pass(None, "export_part").unwrap().allow_failing, None);
        assert_eq!(open.pass(Some("unneeded"), "export_part").unwrap().allow_failing, None, "a reason nothing needs is not echoed");
        assert_eq!(Door::default().pass(None, "export_part").unwrap().allow_failing, None, "a part with no checks has no door");
        let mut over = parcad_evaluation::BriefReport::none(false);
        over.verdict = "over: 110 mm along x against a 95 mm envelope".into();
        assert!(over.failing());
        let briefed = Door { verdicts: parcad_evaluation::Verdicts { checks: Some(passed.clone()), brief: Some(over), print_check: None, form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        assert_eq!(briefed.pass(None, "save_project").unwrap().allow_failing, None, "a brief never refuses a save, nor refuses with nothing to name");

        // The second slot: a failing print_check refuses through the same
        // argument, a flagged one passes, and one reason opens both verdicts.
        let print = |failed: Vec<parcad_evaluation::PrintFinding>, flagged: Vec<parcad_evaluation::PrintFinding>| parcad_evaluation::PrintCheck {
            verdict: if !failed.is_empty() { "failed" } else if !flagged.is_empty() { "flagged" } else { "passed" },
            failed,
            flagged,
            tricks: Vec::new(),
            unlisted: 0,
            thinnest: None,
            bodies: Vec::new(),
            not_printed: None,
            floor_mm: parcad_evaluation::print::FLOOR_MM,
            minimum_mm: parcad_evaluation::print::MINIMUM_MM,
            overhang_deg: 45.0,
            overhang_deg_from: "the default, the slicers' usual",
            samples: 1,
            note: "",
        };
        let feather = parcad_evaluation::PrintFinding {
            kind: "thin",
            what: "material thins to 0 mm where `cable` meets `slot` at 15.0°, at [0, -13.768, 2]".into(),
            fix: String::new(),
            body: None,
            thickness_mm: Some(0.0),
            thin_kind: Some("feather"),
            removed_mm3: None,
            unsupported_mm2: None,
            at: Some([0.0, -13.768, 2.0]),
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: Vec::new(),
        };
        let refused = Door { verdicts: parcad_evaluation::Verdicts { checks: Some(passed.clone()), brief: None, print_check: Some(print(vec![feather.clone()], Vec::new())), form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        assert_eq!(
            refused.pass(None, "export_part").unwrap_err(),
            "export_part refused: print_check fails, nothing prints under 0.3 mm — material thins to 0 mm \
             where `cable` meets `slot` at 15.0°, at [0, -13.768, 2]. Fix the part and call again. Writing \
             it anyway is the user's decision, not yours: tell them what fails, and pass allow_failing only \
             with the reason they give you."
        );
        assert_eq!(refused.pass(Some("a knife edge the user wants"), "export_part").unwrap().allow_failing, Some("a knife edge the user wants".into()));
        let flagged = Door { verdicts: parcad_evaluation::Verdicts { checks: None, brief: None, print_check: Some(print(Vec::new(), vec![feather.clone()])), form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        assert_eq!(flagged.pass(None, "save_project").unwrap().allow_failing, None, "a flag passes the door");
        let pieces = parcad_evaluation::PrintFinding { kind: "pieces", what: "the part is 9 separate pieces, not one".into(), thickness_mm: None, thin_kind: None, at: None, ..feather.clone() };
        let split = Door { verdicts: parcad_evaluation::Verdicts { checks: None, brief: None, print_check: Some(print(vec![pieces], Vec::new())), form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        let message = split.pass(None, "export_part").unwrap_err();
        assert!(message.starts_with("export_part refused: print_check fails — the part is 9 separate pieces, not one. Fix"), "no 0.3 mm floor behind a split: {message}");
        let both = Door { verdicts: parcad_evaluation::Verdicts { checks: Some(failed), brief: None, print_check: Some(print(vec![feather], Vec::new())), form: None, symmetry: None, press_fit: None }, measuring: Vec::new() };
        let message = both.pass(None, "save_project").unwrap_err();
        assert!(message.starts_with("save_project refused: 1 of the part's own check fails — clear top↔stacks"), "{message}");
        assert!(message.contains("; and print_check fails, nothing prints under 0.3 mm — material thins"), "{message}");
        assert_eq!(both.pass(Some("both accepted for a test piece"), "save_project").unwrap().allow_failing, Some("both accepted for a test piece".into()));
    }

    /// A motion pair that another call would finish refuses whatever reason is
    /// given; one longer than this host gives any call is the user's to accept,
    /// and goes out named as not measured.
    #[test]
    fn what_no_call_can_measure_is_accepted_by_name_and_what_one_can_is_not() {
        let door = |seconds: Option<u64>| Door {
            verdicts: Default::default(),
            measuring: vec![parcad_evaluation::Pending { field: "checks", done: Some(12), of: Some(40), needs_more_than_s: seconds }],
        };
        for unfinished in [None, Some(20)] {
            let refused = door(unfinished).pass(Some("the user is in a hurry"), "export_part").unwrap_err();
            assert!(refused.contains("not judged yet"), "{refused}");
        }
        let refused = door(Some(600)).pass(None, "save_project").unwrap_err();
        assert!(refused.starts_with("save_project refused: not measured, so neither passed nor failed: the part's own checks: 12 of the 40 motion pairs"), "{refused}");
        assert!(refused.contains("Calling again gets no further") && !refused.contains("Fix the part"), "{refused}");
        let passed = door(Some(600)).pass(Some("it turned on the last print"), "save_project").unwrap();
        assert_eq!(passed.allow_failing.as_deref(), Some("it turned on the last print"));
        assert!(passed.not_measured[0].contains("takes more than 600 s, all this host gives a call"), "{passed:?}");
        assert_eq!(Door::default().pass(None, "save_project").unwrap(), Passed::default());
    }

    /// Documents are built from JSON rather than from `Op` values: this is the
    /// shape a DSL script actually produces, and the reporting bug these tests
    /// exist for was a mismatch between that shape and an assumption about it.
    fn doc(json: serde_json::Value) -> Doc {
        parse_graph(json).expect("the test graph should parse")
    }

    /// The probe's own refusals, which fire before any worker is spawned.
    /// Both callers of this capability are agents, so the message has to name
    /// the fix, not just the failure.
    /// What a call asks for is bounded by its account: 600 s of kernel is 60
    /// on a server and 600 for a local user, whose limits are today's.
    #[test]
    fn a_budget_is_what_was_asked_within_what_the_account_allows() {
        let tenants = crate::tenant::tests::fresh_root("tenants");
        let on_server = crate::tenant::scope(crate::tenant::tests::hosted_at("a", &tenants), || {
            (budget(Some(600.0)), budget(None))
        });
        assert_eq!(on_server.0.kernel, Duration::from_secs(60));
        assert_eq!(on_server.0.script, Duration::from_secs(30), "a server's script stops at 30 s, however much kernel it asks for");
        assert_eq!(on_server.1.kernel, parcad_occt::default_timeout().min(Duration::from_secs(60)));

        let local = crate::tenant::tests::local_at(&tenants);
        let asked = crate::tenant::scope(local.clone(), || budget(Some(600.0)));
        assert_eq!(asked.kernel, Duration::from_secs(600));
        assert_eq!(asked.script, Duration::from_secs(600));
        let unasked = crate::tenant::scope(local.clone(), || budget(None));
        assert_eq!(unasked.kernel, parcad_occt::default_timeout(), "absent, the host's default");
        assert_eq!(unasked.script, crate::script::BACKSTOP);
        let tiny = crate::tenant::scope(local, || budget(Some(0.1)));
        assert_eq!(tiny.kernel, Duration::from_secs(1), "a second is the floor");
        assert_eq!(tiny.script, crate::script::BACKSTOP, "the backstop is never below its own");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// A hosted kernel call runs only inside a call admitted as a build,
    /// which holds the account's and the server's slots for all of it, and
    /// is counted there; one outside is a route that skipped admission and
    /// says so. A local host has no cap, or `--builds N`'s.
    #[test]
    fn a_hosted_kernel_call_needs_an_admitted_build_and_a_local_one_does_not() {
        use std::sync::{Arc, Barrier};
        let tenants = crate::tenant::tests::fresh_root("tenants");
        let account = crate::tenant::tests::hosted_at("a", &tenants);
        let refused = crate::tenant::scope(account.clone(), || kernel(|| Ok(()))).unwrap_err();
        assert!(refused.contains("reached the kernel without a build slot, which is a bug in parcad"), "{refused}");

        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let ask = |tool, kind| crate::limits::Ask { tool, arguments: b"{}", kind, exports: false, loops: true };
        let light = runtime.block_on(crate::limits::admit(&account, &ask("read_docs", crate::limits::Kind::Light))).unwrap();
        let inside_light = crate::tenant::scope(account.clone(), || crate::limits::enter(Some(light), || kernel(|| Ok(()))));
        assert!(inside_light.is_err(), "a light call holds no build slot, and a kernel call in it is refused");
        let build = runtime.block_on(crate::limits::admit(&account, &ask("evaluate_part", crate::limits::Kind::Build))).unwrap();
        let ran = crate::tenant::scope(account.clone(), || crate::limits::enter(Some(build), || kernel(|| Ok(7))));
        assert_eq!(ran, Ok(7));

        let local = crate::tenant::tests::local_at(&tenants);
        let inside = Arc::new(Barrier::new(4));
        let builders: Vec<_> = (0..3)
            .map(|_| {
                let local = local.clone();
                let inside = inside.clone();
                std::thread::spawn(move || {
                    crate::tenant::scope(local, || {
                        kernel(|| {
                            inside.wait();
                            Ok(())
                        })
                    })
                })
            })
            .collect();
        inside.wait();
        for builder in builders {
            builder.join().unwrap().unwrap();
        }
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn probe_step_refuses_a_relative_path_and_names_the_fix() {
        let error = probe_step("exports/part.step", true).unwrap_err();
        assert!(error.contains("not an absolute path"), "{error}");
        assert!(error.contains("full path"), "{error}");
    }

    /// A hosted account has no screen, editor or slicer, and the server's disk
    /// is not its to read: each refusal names what to do instead, and a local
    /// user is unchanged.
    #[test]
    fn hosted_mode_refuses_what_only_a_machine_of_your_own_can_do() {
        let tenants = crate::tenant::tests::fresh_root("tenants");
        crate::tenant::scope(crate::tenant::tests::hosted_at("a", &tenants), || {
            assert!(editor().is_none(), "no pencil to show");
            let error = open_in_editor("/nowhere/part.js").unwrap_err();
            assert!(error.contains("read_project returns its text"), "{error}");
            let error = open_in_default_app("/nowhere/part.stl").unwrap_err();
            assert!(error.contains("written at /nowhere/part.stl on the server"), "{error}");
            assert!(error.contains("your own machine"), "{error}");
            let error = reveal("/nowhere/part.stl").unwrap_err();
            assert!(error.contains("no file manager"), "{error}");
            // A file that exists and is not the account's: refused before it is looked at.
            let error = probe_step("/etc/passwd", true).unwrap_err();
            assert!(error.contains("reads no file from its own disk"), "{error}");
            assert!(error.contains("evaluate_part"), "{error}");
        });

        assert!(editor().is_some(), "a local user is offered an editor");
        assert!(open_in_editor("/nowhere/part.js").unwrap_err().contains("nothing at"));
        assert!(open_in_default_app("/nowhere/part.stl").unwrap_err().contains("nothing at"));
        assert!(reveal("/nowhere/part.stl").unwrap_err().contains("nothing at"));
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// "@session" is the script on *this* account's screen: another account's
    /// open part is not it.
    #[test]
    fn the_session_script_belongs_to_the_account_that_opened_it() {
        let tenants = crate::tenant::tests::fresh_root("tenants");
        let a = crate::tenant::tests::hosted_at("a", &tenants);
        let b = crate::tenant::tests::hosted_at("b", &tenants);
        crate::tenant::scope(a.clone(), || {
            crate::projects::write("bracket", "return box(1,1,1);").unwrap();
            crate::session::open("bracket", "tab-a").unwrap();
        });
        let on_a = crate::tenant::scope(a, || resolve_script(None, Some(SESSION), &[], None)).unwrap();
        assert_eq!(on_a.script, "return box(1,1,1);");
        let on_b = crate::tenant::scope(b, || resolve_script(None, Some(SESSION), &[], None)).unwrap_err();
        assert!(on_b.contains("open_project"), "the refusal names the fix: {on_b}");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn probe_step_refuses_a_missing_file_and_names_the_fix() {
        let missing = std::env::temp_dir().join("parcad-definitely-not-here.step");
        let error = probe_step(missing.to_str().unwrap(), true).unwrap_err();
        assert!(error.contains("no file at"), "{error}");
        assert!(error.contains(".step"), "{error}");
    }

    #[test]
    fn treatments_are_reported_in_dependency_order_with_their_parameters() {
        let treatments = treatments(&doc(serde_json::json!({
            "root": 2,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "fillet", "child": 0, "radius": 2, "selector": ">Z" },
                { "op": "chamfer", "child": 1, "distance": 1, "selector": "<Z" },
            ],
        })), &[
            parcad_occt::protocol::TreatmentEdges { node: 1, edges: 4, convex: 4, concave: 0, before_cuts: Vec::new() },
            parcad_occt::protocol::TreatmentEdges { node: 2, edges: 4, convex: 4, concave: 0, before_cuts: Vec::new() },
        ]);

        let reported: Vec<_> = treatments
            .iter()
            .map(|t| (t.node, t.op.as_str(), t.amount_mm, t.continuity.as_deref(), t.edges))
            .collect();
        assert_eq!(
            reported,
            [
                (1, "fillet", 2.0, Some("tangent"), Some(4)),
                (2, "chamfer", 1.0, None, Some(4)),
            ]
        );
    }

    /// `.smooth()` and `.squircle()` are DSL spellings of a G2 fillet, not ops.
    /// The transport-side summary this replaced looked for nodes named `smooth`
    /// and `squircle`, which no graph has ever contained.
    #[test]
    fn a_smooth_is_reported_as_a_fillet_asking_for_curvature() {
        let treatments = treatments(&doc(serde_json::json!({
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 2,
                    "selector": ">Z",
                    "recipe": { "continuity": "curvature" },
                },
            ],
        })), &[]);

        assert_eq!(treatments.len(), 1);
        assert_eq!(treatments[0].op, "fillet");
        assert_eq!(treatments[0].continuity.as_deref(), Some("curvature"));
    }

    /// The exact kernel, for every test below that needs geometry.
    ///
    /// Those are `#[ignore]`d because they need the worker binary, which
    /// `cargo test` does not build: run them with
    /// `PARCAD_OCCT_WORKER=$PWD/target/release/parcad-occt-worker cargo test -p
    /// parcad-host -- --ignored`, which is what `tools/check.sh` does once it
    /// has built the worker.
    const NEEDS_WORKER: &str = "needs the kernel worker: tools/build-worker.sh, then \
        PARCAD_OCCT_WORKER=$PWD/target/release/parcad-occt-worker cargo test -p parcad-host -- --ignored";

    /// The part evaluated as a model is told to: called again while its
    /// motion checks wait on units a call's time left, with more time when a
    /// call finished none, so a busy machine slows a test and fails none.
    fn brep(doc: &Doc) -> Evaluated {
        let mut budget = None;
        for _ in 0..20 {
            let evaluated = evaluate(doc, budget).expect("the part should build");
            match evaluated.measuring.iter().find(|pending| pending.field == "checks" && pending.done.is_some()) {
                None => return evaluated,
                Some(waiting) => {
                    if let Some(seconds) = waiting.needs_more_than_s {
                        budget = Some(Duration::from_secs(seconds * 2));
                    }
                }
            }
        }
        panic!("the motion checks were still waiting after twenty evaluates");
    }

    /// A build's checks are judged once and kept with it: the next evaluate
    /// of the same graph says what was kept, where it used to sweep the part
    /// for a `wall` check again.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_checks_are_judged_once_for_a_build() {
        crate::projects::tests::scoped(|_| {
            let _cache = own_build_cache(&[&tenant::current()]);
            let part = doc(serde_json::json!({
                "units": "mm", "root": 0,
                "checks": [{ "size": { "is": [10, 20, 30] } }],
                "nodes": [{ "op": "cuboid", "size": { "x": 10, "y": 20, "z": 30 } }]
            }));
            let judged = brep(&part).snapshot.verdicts.checks.expect("the script carries a check");
            assert_eq!((judged.verdict, judged.passed), ("passed", 1));
            with_builds(|builds| builds[0].checks.as_mut().expect("kept with the build").passed = 7);
            let again = brep(&part);
            assert!(again.snapshot.reused_build);
            assert_eq!(again.snapshot.verdicts.checks.expect("still judged").passed, 7, "read from the build");
        });
    }

    /// The window draws a part before its exact figures, pairs, checks and
    /// print check are measured, and fills them in step by step; the last step's snapshot is
    /// the one `evaluate` returns, and an evaluate after it measures nothing.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_window_measures_after_drawing_and_ends_where_evaluate_does() {
        crate::projects::tests::scoped(|_| {
            let part = doc(serde_json::json!({
                "units": "mm", "root": 6,
                "checks": [{ "clear": ["base", "lid"], "atLeast": 0.5 }],
                "nodes": [
                    { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 4 } },
                    { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 2 } },
                    { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 4 } },
                    { "op": "cylinder", "r": 2, "h": 6 },
                    { "op": "translate", "child": 3, "by": { "x": 30, "y": 0, "z": 0 } },
                    { "op": "sphere", "r": 1 },
                    { "op": "bodies", "bodies": [
                        { "name": "base", "child": 0 }, { "name": "lid", "child": 2 }, { "name": "pin", "child": 4 }] }
                ]
            }));
            let comparable = |snapshot: &EvaluationSnapshot| {
                let mut value = serde_json::to_value(snapshot).unwrap();
                for key in ["kernel_ms", "reused_build"] {
                    value.as_object_mut().unwrap().remove(key);
                }
                value
            };
            let cache = own_build_cache(&[&tenant::current()]);
            let first = evaluate_first(&part, None).expect("the part should build");
            let fields = |pending: &[parcad_evaluation::Pending]| pending.iter().map(|p| p.field).collect::<Vec<_>>();
            assert_eq!(fields(&first.measuring), ["volume_mm3", "between_bodies", "checks", "print_check"]);
            assert_eq!((first.measuring[1].done, first.measuring[1].of), (Some(0), Some(3)));
            assert!(first.snapshot.between_bodies.is_empty() && first.snapshot.verdicts.checks.is_none());
            assert!(first.snapshot.verdicts.print_check.is_none() && first.snapshot.verdicts.brief.is_none());
            assert!(first.snapshot.volume_note.is_none(), "not measured yet is not misread");

            let mut steps = Vec::new();
            let last = loop {
                let step = measure_next(&part).expect("measuring should not fail");
                steps.push(fields(&step.measuring));
                if step.measuring.is_empty() {
                    break step.snapshot;
                }
            };
            assert_eq!(steps, [vec!["between_bodies", "checks", "print_check"], vec!["checks", "print_check"], vec!["print_check"], vec![]]);
            let again = brep(&part);
            assert!(again.snapshot.reused_build, "nothing was left for an evaluate to measure");
            assert_eq!(comparable(&again.snapshot), comparable(&last));
            assert!(evaluate_first(&part, None).unwrap().measuring.is_empty(), "a measured build is drawn whole");
            drop(cache);
            let _cache = own_build_cache(&[&tenant::current()]);
            assert_eq!(comparable(&brep(&part).snapshot), comparable(&last), "an evaluate built afresh says the same");
        });
    }

    /// An evaluate out of time for its body pairs names the rest in
    /// `measuring`, judges the print check, leaves the checks that read the
    /// pairs unjudged and the door shut over them; each evaluate after it
    /// measures more, and the last is what an evaluate with time for them all
    /// returns.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn an_evaluate_out_of_time_for_its_pairs_carries_on_where_it_stopped() {
        crate::projects::tests::scoped(|_| {
            // A graph of its own: a worker another test left warm with the same
            // one would hold its pairs, and a held pair is never pending.
            let part = doc(serde_json::json!({
                "units": "mm", "root": 6,
                "checks": [{ "clear": ["base", "lid"], "atLeast": 0.5 }],
                "nodes": [
                    { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 4 } },
                    { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 2 } },
                    { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 4.5 } },
                    { "op": "cylinder", "r": 2.5, "h": 6 },
                    { "op": "translate", "child": 3, "by": { "x": 30, "y": 0, "z": 0 } },
                    { "op": "sphere", "r": 1 },
                    { "op": "bodies", "bodies": [
                        { "name": "base", "child": 0 }, { "name": "lid", "child": 2 }, { "name": "pin", "child": 4 }] }
                ]
            }));
            let comparable = |snapshot: &EvaluationSnapshot| {
                let mut value = serde_json::to_value(snapshot).unwrap();
                for key in ["kernel_ms", "reused_build"] {
                    value.as_object_mut().unwrap().remove(key);
                }
                value
            };
            let cache = own_build_cache(&[&tenant::current()]);
            tests::PAIRS_SHARE_HERE.set(Some(0.0));
            let mut steps = Vec::new();
            let last = loop {
                let evaluated = brep(&part);
                let fields: Vec<&str> = evaluated.measuring.iter().map(|p| p.field).collect();
                let done = evaluated.measuring.first().and_then(|p| p.done);
                let door = Door::of(&evaluated).pass(None, "save_project");
                if let Err(refused) = &door {
                    assert!(refused.contains("Call save_project again with the same arguments"), "{refused}");
                }
                assert!(evaluated.snapshot.verdicts.print_check.is_some(), "the print check reads no pair");
                steps.push((fields, done, door.is_ok()));
                if evaluated.measuring.is_empty() {
                    break evaluated.snapshot;
                }
            };
            tests::PAIRS_SHARE_HERE.set(None);
            let pending = vec!["between_bodies", "checks"];
            assert_eq!(
                steps,
                [(pending.clone(), Some(0), false), (pending.clone(), Some(1), false), (pending, Some(2), false), (vec![], None, true)]
            );
            assert_eq!(last.verdicts.checks.as_ref().map(|c| c.verdict), Some("passed"));
            drop(cache);
            let _cache = own_build_cache(&[&tenant::current()]);
            assert_eq!(comparable(&brep(&part).snapshot), comparable(&last), "an evaluate with time for every pair says the same");
        });
    }

    /// A build meshed for an overview — the chat viewer's, a reply's — is
    /// never handed to what zooms into or prints the part: the window after
    /// it is meshed at 0.01 mm, the STL takes the window's build, and a reply
    /// takes that finer build rather than a coarser one.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_build_meshed_for_an_overview_is_meshed_again_to_be_shown() {
        crate::projects::tests::scoped(|_| {
            let arch = doc(serde_json::json!({
                "units": "mm", "root": 0,
                "nodes": [{ "op": "extrude", "height": 30, "draft": 0,
                            "profile": [[-150, 0], [150, 0], { "bezier": [[0, 300]] }] }]
            }));
            let _cache = own_build_cache(&[&tenant::current()]);
            let viewed = evaluate_to_view(&arch, Duration::from_secs(60)).expect("the part should build");
            assert_eq!(viewed.snapshot.resolution_mm, 0.05, "the chat viewer's");
            let replied = evaluate_naming(&arch, None, &[], MeshFor::Overview).expect("the part should build");
            assert_eq!((replied.snapshot.resolution_mm, replied.snapshot.reused_build), (0.05, true), "a reply's, the viewer's build");
            let windowed = evaluate_first(&arch, None).expect("the part should build");
            assert_eq!((windowed.snapshot.resolution_mm, windowed.snapshot.reused_build), (0.01, false), "the window's, meshed again");
            let stl = export_stl(&arch, None).expect("the part should export");
            assert_eq!((stl.measured.deflection_mm, stl.measured.reused_build), (Some(0.01), true), "the window's build");
            let again = evaluate_naming(&arch, None, &[], MeshFor::Overview).expect("the part should build");
            assert_eq!((again.snapshot.resolution_mm, again.snapshot.reused_build), (0.01, true), "a finer build serves a reply");
        });
    }

    /// A build pushed out of the cache while its checks are judged, as eight
    /// other builds meanwhile do to a mechanism being swept, still replies
    /// with them: the gate saw `checks: null` that way, twice in a row.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn verdicts_judged_on_an_evicted_build_reach_the_reply() {
        crate::projects::tests::scoped(|_| {
            let part = doc(serde_json::json!({
                "units": "mm", "root": 0,
                "checks": [{ "size": { "is": [10, 12, 14] } }],
                "nodes": [{ "op": "cuboid", "size": { "x": 10, "y": 12, "z": 14 } }]
            }));
            let _cache = own_build_cache(&[&tenant::current()]);
            let built = build_exact(&part, None, false, Needs::Everything, MeshFor::Showing).expect("the part should build");
            with_builds(|builds| builds.clear());
            let evaluated = judged(&part, &built, None).expect("the part should be judged");
            assert_eq!(evaluated.snapshot.verdicts.checks.as_ref().map(|c| c.verdict), Some("passed"));
            assert!(evaluated.snapshot.verdicts.print_check.is_some(), "the print check is judged too");
            assert!(evaluated.measuring.is_empty(), "nothing is left to measure: {:?}", evaluated.measuring);
            assert!(Door::of(&evaluated).pass(None, "save_project").is_ok(), "and the door judges it");
        });
    }

    /// A teardrop passes the print check, so the passing verdict is where the
    /// reply says it is in the part and whose it is to keep: without that a
    /// model applied it and reported the hole fixed (docs/PERCEPTION.md, §29).
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_print_trick_that_passes_is_named_in_the_passing_verdict() {
        crate::projects::tests::scoped(|_| {
            let bored = |root: u32| {
                doc(serde_json::json!({
                    "units": "mm", "root": root,
                    "nodes": [
                        { "op": "cuboid", "size": { "x": 20, "y": 12, "z": 16 } },
                        { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 8 } },
                        { "op": "cylinder", "r": 2.25, "h": 22 },
                        { "op": "rotate", "child": 2, "axis": { "x": 0, "y": 1, "z": 0 }, "degrees": 90 },
                        { "op": "translate", "child": 3, "by": { "x": 0, "y": 0, "z": 8 } },
                        { "op": "difference", "base": 1, "tools": [4], "blend": 0 },
                        { "op": "teardrop_holes", "child": 5 }
                    ]
                }))
            };
            let _cache = own_build_cache(&[&tenant::current()]);
            let print_of = |part: &Doc| {
                let built = build_exact(part, None, false, Needs::Everything, MeshFor::Showing).expect("the part should build");
                judged(part, &built, None).expect("the part should be judged").snapshot.verdicts.print_check.expect("a solid is judged")
            };
            let drawn = print_of(&bored(5));
            assert_eq!((drawn.verdict, drawn.tricks.len()), ("flagged", 0), "{:?}", drawn.tricks);
            let pointed = print_of(&bored(6));
            assert_eq!(pointed.verdict, "passed", "{:?}", pointed.flagged);
            // Each side runs the hole's 20 mm and is its radius wide: 2 × 2.25 × 20.
            let trick = match pointed.tricks.as_slice() {
                [trick] => trick,
                other => panic!("one trick, the teardrop: {other:?}"),
            };
            assert_eq!((trick.kind, trick.faces.len()), ("trick", 2));
            assert!(
                trick.what.starts_with("the part carries a print trick: .teardropHoles() made 2 faces, 90 mm² of surface, that the part as drawn does not have"),
                "{}",
                trick.what
            );
        });
    }

    /// A timeout's advice is what this account may still ask for: a hosted
    /// one names its own cap, never the 600 s a local user has.
    #[test]
    fn a_timeout_names_the_cap_this_account_has() {
        let tenants = crate::tenant::tests::fresh_root("timeouts");
        let stopped = |seconds| parcad_occt::OcctError::TimedOut { stage: "measuring the clearance".into(), seconds };
        let hosted = crate::tenant::tests::hosted_at("a", &tenants);
        let (under, at) = crate::tenant::scope(hosted, || (said(stopped(20)), said(stopped(60))));
        assert!(under.contains("pass timeout_s: 60 and call again"), "{under}");
        assert!(at.contains("60s is the most this server gives one build, and timeout_s cannot raise it"), "{at}");
        assert!(at.contains("brew install parcad") && !at.contains("PARCAD_OCCT_TIMEOUT"), "{at}");
        let local = crate::tenant::tests::local_at(&tenants);
        let (under, at) = crate::tenant::scope(local, || (said(stopped(20)), said(stopped(600))));
        assert_eq!(under, format!("{}", stopped(20)), "a local user reads the kernel's own advice");
        assert!(at.contains("600s is the most timeout_s allows"), "{at}");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// The window and an agent must be reading one description of one part.
    ///
    /// The IPC and HTTP transports serialise an `Evaluated`, MCP serialises the
    /// `EvaluationSnapshot` inside it; this asserts they are the same bytes, and
    /// that nothing measured has grown back alongside the mesh. A `report`,
    /// `topology` or `backend` at the top level would be a second account of the
    /// part for the editor to read instead — which is exactly what this replaced.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_window_and_an_agent_are_handed_the_same_description() {
        let _ = NEEDS_WORKER;
        let doc = plate_with_a_hole();
        let evaluated = brep(&doc);

        let mcp = serde_json::to_value(&evaluated.snapshot).expect("the snapshot serialises");
        let window = serde_json::to_value(&evaluated).expect("the evaluation serialises");
        assert_eq!(window["snapshot"], mcp);

        let mut keys: Vec<&str> = window
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["edges", "face_runs", "faces", "indices", "normals", "positions", "snapshot"]
        );
    }

    /// A view is framed on the part, and says so when there is anything else
    /// in the picture.
    ///
    /// A 10 mm cube, the 100 mm wall it mounts on 20 mm in front of it, and
    /// a second cube 500 mm away, both references. The frame and the ruler
    /// are the cube's — 5 mm, where the wall's frame carried a 50 mm rule
    /// and the cube a few pixels — the wall is drawn where it falls inside
    /// that frame, and the far cube is reported out of view rather than
    /// left to be inferred missing from the picture.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_view_is_framed_on_the_part_and_names_what_it_left_out() {
        let doc = doc(serde_json::json!({
            "root": 5,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "cuboid", "size": { "x": 100, "y": 2, "z": 100 } },
                { "op": "translate", "child": 1, "by": { "x": 0, "y": -20, "z": 0 } },
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "translate", "child": 3, "by": { "x": 500, "y": 0, "z": 0 } },
                { "op": "bodies", "bodies": [
                    { "name": "part", "child": 0 },
                    { "name": "wall", "child": 2, "reference": true },
                    { "name": "far", "child": 4, "reference": true },
                ] },
            ],
        }));
        let evaluated = brep(&doc);
        assert_eq!(evaluated.snapshot.size, [10.0, 10.0, 10.0]);
        let renders = render(
            &evaluated,
            &doc,
            &RenderSpec {
                views: &[parcad_core::view::View::Iso, parcad_core::view::View::Front],
                size: 128,
                regions: false,
                materials: false,
                section: None,
            },
        )
        .expect("the part should render");
        for render in &renders.views {
            let view = &render.summary;
            assert_eq!(view.scale_mm, Some(5.0), "{}: the ruler is the cube's", view.view);
            assert_eq!(view.framed_on.as_deref(), Some(&["part".to_string()][..]), "{}", view.view);
            assert_eq!(view.references_out_of_view.as_deref(), Some(&["far".to_string()][..]), "{}", view.view);
            assert_eq!(view.framing.as_deref(), Some(parcad_evaluation::REFERENCE_FRAMING));
        }

        // A part with no reference says nothing about its frame.
        let plain = brep(&plate_with_a_hole());
        let renders = render(
            &plain,
            &plate_with_a_hole(),
            &RenderSpec {
                views: &[parcad_core::view::View::Iso],
                size: 128,
                regions: false,
                materials: false,
                section: None,
            },
        )
        .expect("the plate should render");
        let view = &renders.views[0].summary;
        assert!(view.framed_on.is_none() && view.references_out_of_view.is_none() && view.framing.is_none());
    }

    /// A shape the root never reaches is a line the author meant to use.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_shape_the_root_never_reaches_is_counted_as_unused() {
        let doc = doc(serde_json::json!({
            "root": 0,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "sphere", "r": 4 },
            ],
        }));
        assert_eq!(brep(&doc).snapshot.unused_nodes, 1);
    }

    /// A part with a named hole through it, for the perception tests: the hole
    /// is visible from the top and hidden from the bottom-facing shading of a
    /// plain render, which is the distinction a region map exists to make.
    fn plate_with_a_hole() -> Doc {
        doc(serde_json::json!({
            "root": 3,
            "nodes": [
                { "op": "cuboid", "size": { "x": 40, "y": 40, "z": 6 }, "tag": "plate" },
                { "op": "cylinder", "r": 6, "h": 20, "tag": "bore" },
                { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 0 } },
                { "op": "difference", "base": 0, "tools": [2], "blend": 0 },
            ],
        }))
    }

    /// A lever on a pin pushing a slider, in boxes: the `lever` turns -18°
    /// about +z through (-30, 0, 0); the `pusher` under its tip slides along
    /// y by the law that keeps its +y face 0.05 mm below the lever's -y face
    /// at x = 12, sampled into knots as dsl.ts would; a `stop` stands in the
    /// lever's path 0.52 mm clear of it at the end of the swing. The reply
    /// carries the resolved mechanism for a viewer, and every mechanism check
    /// judged on the coupled sweep: the two that hold and the one that asks
    /// for more clearance than the stop leaves.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_mechanism_is_judged_over_its_drive_and_the_reply_carries_it() {
        let lever_face_y = |x: f64, degrees: f64| {
            let (s, c) = degrees.to_radians().sin_cos();
            ((x + 30.0 - 4.0 * s) / c) * s - 4.0 * c
        };
        let law: Vec<[f64; 2]> = (0..=32).map(|i| i as f64 / 32.0).map(|t| [t, lever_face_y(12.0, -18.0 * t) + 4.0]).collect();
        let doc = doc(serde_json::json!({
            "root": 8,
            "nodes": [
                { "op": "cuboid", "size": { "x": 80, "y": 50, "z": 5 } },
                { "op": "translate", "child": 0, "by": { "x": 0, "y": -15, "z": -3.5 } },
                { "op": "cuboid", "size": { "x": 60, "y": 8, "z": 6 } },
                { "op": "translate", "child": 2, "by": { "x": 0, "y": 0, "z": 3 } },
                { "op": "cuboid", "size": { "x": 7, "y": 9.95, "z": 6 } },
                { "op": "translate", "child": 4, "by": { "x": 8.5, "y": -9.025, "z": 3 } },
                { "op": "cuboid", "size": { "x": 6, "y": 10, "z": 6 } },
                { "op": "translate", "child": 6, "by": { "x": 17, "y": -26, "z": 3 } },
                { "op": "bodies", "bodies": [
                    { "name": "base", "child": 1 },
                    { "name": "lever", "child": 3 },
                    { "name": "pusher", "child": 5 },
                    { "name": "stop", "child": 7 }
                ] }
            ],
            "mechanism": { "drive": [0, 1], "joints": [
                { "body": "lever", "turns": { "about": "z", "at": [-30, 0, 0] }, "knots": [[0, 0], [1, -18]] },
                { "body": "pusher", "slides": { "along": "y" }, "knots": law }
            ] },
            "checks": [
                { "moves": "all", "atLeast": 0.3 },
                { "pushes": ["lever", "pusher"], "within": 0.15, "why": "the lever must drive the pusher" },
                { "moves": ["stop"], "atLeast": 0.8 }
            ]
        }));
        let evaluated = brep(&doc);
        let reply = serde_json::to_value(&evaluated.snapshot).expect("the snapshot serialises");
        println!("mechanism: {}", serde_json::to_string_pretty(&reply["mechanism"]).unwrap());
        println!("checks: {}", serde_json::to_string_pretty(&reply["checks"]).unwrap());
        let joints = reply["mechanism"]["joints"].as_array().expect("the resolved mechanism rides with the reply");
        assert_eq!(joints.len(), 2);
        assert_eq!((joints[0]["body"].as_str(), joints[0]["kind"].as_str(), joints[0]["axis"][2].as_f64()), (Some("lever"), Some("turn"), Some(1.0)));
        assert_eq!((joints[1]["kind"].as_str(), joints[1]["knots"].as_array().map(Vec::len)), (Some("slide"), Some(33)));
        let checks = &reply["checks"];
        assert_eq!(checks["verdict"], "failed");
        assert_eq!(checks["passed"], 2);
        let verdicts: Vec<&str> = checks["mechanism"].as_array().unwrap().iter().map(|m| m["verdict"].as_str().unwrap()).collect();
        assert_eq!(verdicts, ["passed", "passed", "failed"]);
        let all = &checks["mechanism"][0];
        assert_eq!((all["a"].as_str(), all["b"].as_str(), all["at_drive"].as_f64()), (Some("lever"), Some("stop"), Some(1.0)));
        assert_eq!(all["least_clearance_mm"], 0.521);
        assert!(all["certified_above_mm"].as_f64().is_some_and(|c| c >= 0.3));
        assert_eq!(all["poses"].as_object().unwrap().keys().collect::<Vec<_>>(), ["lever", "pusher"]);
        let pushed = &checks["mechanism"][1];
        assert_eq!(pushed["kind"], "pushes");
        assert!(pushed["widest_gap_mm"].as_f64().is_some_and(|g| (g - 0.05).abs() < 0.002), "{pushed}");
        assert!(pushed["certified_gap_below_mm"].as_f64().is_some_and(|g| g <= 0.15));
        assert_eq!(checks["failed"][0]["check"], "moves stop atLeast 0.8");
        assert_eq!(checks["failed"][0]["mismatch"], "lever and stop come within 0.521 mm at drive 1, under 0.8");
    }

    /// A one-joint mechanism is today's `turns` check: the hinged box's lid
    /// against its base, swept as a mechanism pair with the object in the lid
    /// riding along, measures the same least clearance at the same pose as
    /// the single-body sweep, and bites the object on the base as deep and
    /// at the same angle.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_one_joint_mechanism_measures_what_the_hinged_box_turns_check_does() {
        let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/hinged-box.js")).unwrap();
        let mut graph = crate::script::build_graph(&source).unwrap();
        let turns: Vec<serde_json::Value> = graph["checks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c.get("turns").is_some() && c.get("clearOf").is_some())
            .cloned()
            .collect();
        assert_eq!(turns.len(), 2, "the lid against the base, and against the object");
        graph["checks"] = serde_json::json!([turns[0], turns[1], { "moves": ["lid"], "atLeast": 0.3 }]);
        graph["mechanism"] = serde_json::json!({ "drive": [0, 1], "joints": [
            { "body": "lid", "turns": { "about": "x", "at": [0, -28, 16.2] }, "knots": [[0, 0], [1, -170]] },
            { "body": "object2", "on": "lid" }
        ] });
        let doc = parse_graph(graph).unwrap();
        let evaluated = brep(&doc);
        let checks = evaluated.snapshot.verdicts.checks.as_ref().unwrap();
        let [against_base, against_object] = checks.motions.as_slice() else { panic!("two turns checks") };
        let [mechanism] = checks.mechanism.as_slice() else { panic!("one moves check") };
        println!("turns: {}\nmechanism: {}", serde_json::to_string(&checks.motions).unwrap(), serde_json::to_string(mechanism).unwrap());
        assert_eq!(against_base.verdict, "passed");
        assert_eq!(mechanism.verdict, "failed", "the lid bites the object as the turns check finds");
        assert_eq!(mechanism.least_clearance_mm, against_base.least_clearance_mm);
        assert_eq!(mechanism.certified_above_mm, None, "a check one pair of which bites proves nothing, as the turns check does");
        assert_eq!(mechanism.deepest_mm, against_object.deepest_mm);
        assert_eq!((mechanism.a.as_deref(), mechanism.b.as_deref()), (Some("lid"), Some("object")));
        let bite_at = against_object.at_degrees.unwrap() / -170.0;
        assert!((mechanism.at_drive.unwrap() - bite_at).abs() < 1e-3, "{} vs {bite_at}", mechanism.at_drive.unwrap());
    }

    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_render_comes_back_as_a_png_of_the_size_asked_for() {
        let doc = plate_with_a_hole();
        let renders = render(
            &brep(&doc),
            &doc,
            &RenderSpec {
                views: &[parcad_core::view::View::Iso, parcad_core::view::View::Top],
                size: 128,
                regions: false,
                materials: false,
                section: None,
            },
        )
        .expect("the plate should render");

        let named: Vec<_> = renders
            .views
            .iter()
            .map(|r| r.summary.view.as_str())
            .collect();
        assert_eq!(named, ["iso", "top"], "views come back in the order asked");

        for render in &renders.views {
            assert_eq!((render.summary.width, render.summary.height), (128, 128));
            // Encoded, not just allocated: a caller receives these bytes and
            // has no way to tell a truncated buffer from a dark render.
            assert_eq!(
                &render.image.to_png().unwrap()[..8],
                b"\x89PNG\r\n\x1a\n",
                "the {} view should be a PNG",
                render.summary.view
            );
        }
    }

    /// A section reports the plane it actually cut, and how much it opened.
    ///
    /// Both halves matter to a caller that cannot see. The resolved `at_mm` and
    /// `keep` are what let it move the plane by a known amount next time, and
    /// `cut_fraction` is the difference between "the part is solid there" and
    /// "the section missed" — two conclusions from one identical-looking image.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_sectioned_view_says_which_plane_it_cut_and_how_much_it_opened() {
        let doc = plate_with_a_hole();
        let evaluated = brep(&doc);
        let spec = |section| RenderSpec {
            views: &[parcad_core::view::View::Front],
            size: 128,
            regions: false,
            materials: false,
            section,
        };

        let renders = render(
            &evaluated,
            &doc,
            &spec(Some(parcad_core::view::Section {
                axis: parcad_core::view::Axis::Y,
                at_mm: None,
                keep: None,
            })),
        )
        .expect("the plate should render");

        let cut = renders.views[0]
            .summary
            .section
            .as_ref()
            .expect("a sectioned view reports its plane");
        assert_eq!((cut.axis.as_str(), cut.at_mm), ("y", 0.0));
        // The front view looks from -Y, so the half in the way is the one below.
        assert_eq!(cut.keep, "above");
        assert!(
            cut.cut_fraction > 0.5,
            "a 40 mm plate cut through the middle is mostly cut face, not {:.3}",
            cut.cut_fraction
        );

        // The same plane 60 mm clear of a 40 mm plate touches nothing, and the
        // picture that comes back is an ordinary front view.
        let renders = render(
            &evaluated,
            &doc,
            &spec(Some(parcad_core::view::Section {
                axis: parcad_core::view::Axis::Y,
                at_mm: Some(-60.0),
                keep: None,
            })),
        )
        .expect("the plate should render");
        assert_eq!(
            renders.views[0]
                .summary
                .section
                .as_ref()
                .expect("still a section")
                .cut_fraction,
            0.0
        );

        // And an ordinary render says nothing about a section at all, rather
        // than reporting one it did not take.
        let renders = render(&evaluated, &doc, &spec(None)).expect("the plate should render");
        assert!(renders.views[0].summary.section.is_none());
    }

    /// A region map colours each pixel by the face under it, and a face's tag
    /// is what the kernel's lineage says: the plate's top face is `plate`, the
    /// wall of the hole is `bore` — a subtracted tool owning the hole it made
    /// is the point of tagging a cutter at all.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_region_map_names_every_tag_and_what_it_covers() {
        let doc = plate_with_a_hole();
        let evaluated = brep(&doc);
        let renders = render(
            &evaluated,
            &doc,
            &RenderSpec {
                views: &[parcad_core::view::View::Iso, parcad_core::view::View::Top],
                size: 128,
                regions: true,
                materials: false,
                section: None,
            },
        )
        .expect("the plate should render");

        let legend = |i: usize| {
            renders.views[i]
                .summary
                .regions
                .as_ref()
                .expect("a region map reports its legend")
        };
        // From the corner both surfaces show: the plate's faces and the
        // wall of the bore.
        let visible: Vec<_> = legend(0).iter().filter(|r| r.visible).map(|r| r.tag.as_str()).collect();
        assert_eq!(visible, ["plate", "bore"]);
        assert!(
            legend(0).iter().all(|r| r.color.starts_with('#')),
            "a legend without colours cannot be read against the image: {:?}",
            legend(0)
        );
        // Straight down, the bore's wall is edge-on: not one pixel is its,
        // and the legend says so rather than dropping the tag. Nothing is
        // unclaimed either way, because every face has a name.
        let bore = legend(1).iter().find(|r| r.tag == "bore").expect("every tag is listed");
        assert!(!bore.visible && bore.pixels == 0, "{bore:?}");
        assert_eq!(renders.views[1].summary.unclaimed_fraction, Some(0.0));

        // The drawn key sits beside the part rather than over it, so the frame
        // is wider than it is tall and the part still occupies the square it
        // would have had with no legend at all.
        let (w, h) = (
            renders.views[0].summary.width,
            renders.views[0].summary.height,
        );
        assert_eq!(h, 128);
        assert!(w > h, "the legend is drawn inside the frame again: {w}x{h}");
    }

    /// A fillet's faces are coloured for the faces its edge lay between, so
    /// a treatment is attributed rather than left unclaimed, and a tag on the
    /// treatment itself names what it left.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_fillet_is_attributed_to_the_faces_it_rounded() {
        let doc = doc(serde_json::json!({
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 20 }, "tag": "body" },
                { "op": "fillet", "child": 0, "radius": 3, "selector": ">Z", "tag": "top_rim" },
            ],
        }));
        let evaluated = brep(&doc);
        // Every face carries `body`; the rounded ones also carry `top_rim`,
        // and `body` is the nearest, so it is what the map colours by.
        assert!(evaluated.faces.iter().all(|f| f.tags.first().map(String::as_str) == Some("body")));
        assert!(evaluated.faces.iter().any(|f| f.tags.iter().any(|t| t == "top_rim")));

        let renders = render(
            &evaluated,
            &doc,
            &RenderSpec {
                views: &[parcad_core::view::View::Iso],
                size: 128,
                regions: true,
                materials: false,
                section: None,
            },
        )
        .expect("the cube should render");
        assert_eq!(renders.views[0].summary.unclaimed_fraction, Some(0.0));
    }

    /// Every view says where its camera was, because a view name is absolute.
    ///
    /// `front` looks along +Y whichever way the part faces, and a session that
    /// read it as the front of its car misread two rounds of images. The numbers
    /// and the sentence come off the same matrix, so neither can drift.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn every_rendered_view_says_which_way_it_looked() {
        let doc = plate_with_a_hole();
        let renders = render(
            &brep(&doc),
            &doc,
            &RenderSpec {
                views: &parcad_core::view::View::ALL,
                size: 64,
                regions: false,
                materials: false,
                section: None,
            },
        )
        .expect("the plate should render");

        let front = renders
            .views
            .iter()
            .find(|r| r.summary.view == "front")
            .expect("a front view");
        assert_eq!(front.summary.axes.looks_along, [0.0, 1.0, 0.0]);
        assert_eq!(front.summary.axes.up, [0.0, 0.0, 1.0]);
        assert_eq!(front.summary.axes.right, [1.0, 0.0, 0.0]);
        assert_eq!(
            front.summary.axes.summary,
            "looks along +y and shows the xz plane, with +x right and +z up"
        );

        for r in &renders.views {
            let a = &r.summary.axes;
            let length = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            assert!((length(a.looks_along) - 1.0).abs() < 1e-3, "{:?}", a);
            assert!(!a.summary.is_empty());
        }
    }

    /// The number that catches a feature built in the wrong place.
    ///
    /// Every other measurement in the reply is symmetric about the origin for
    /// this plate and would be identical with the bore anywhere along X. The
    /// per-tag box is the one that says where the bore actually went — and it
    /// is the exact extent of the faces the kernel says the tag owns, so it
    /// reads 6.000..18.000 rather than a mesh spacing short of that.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_tag_is_reported_where_its_own_faces_are() {
        // The tag goes on the placement, not on the primitive, which is what
        // `.at(...).tag(...)` writes — a tag names one node, and the node this
        // one names is the cylinder where it ended up.
        let doc = doc(serde_json::json!({
            "root": 3,
            "nodes": [
                { "op": "cuboid", "size": { "x": 40, "y": 40, "z": 6 }, "tag": "plate" },
                { "op": "cylinder", "r": 6, "h": 20 },
                { "op": "translate", "child": 1, "by": { "x": 12, "y": 0, "z": 0 }, "tag": "bore" },
                { "op": "difference", "base": 0, "tools": [2], "blend": 0 },
            ],
        }));

        let snapshot = brep(&doc).snapshot;
        assert!(
            snapshot.unlocated_tags.is_empty(),
            "{:?}",
            snapshot.unlocated_tags
        );

        let extent = |tag: &str| {
            snapshot
                .tag_extents
                .iter()
                .find(|e| e.tag == tag)
                .unwrap_or_else(|| panic!("no extent for {tag}"))
        };
        assert_eq!(extent("plate").center, [0.0, 0.0, 0.0]);
        assert_eq!(extent("bore").center, [12.0, 0.0, 0.0]);
        assert_eq!(extent("bore").bounds_min, [6.0, -6.0, -3.0]);
        assert_eq!(extent("bore").bounds_max, [18.0, 6.0, 3.0]);
        assert_eq!(extent("bore").faces, 1);
    }

    /// The number the tool exists for. The plate is 40 wide with a 12mm bore,
    /// so a ray across it at mid-height crosses 14mm of material, then air,
    /// then 14mm again — a closed form, and now an exact one: the crossings
    /// are intersections with the kernel's own surfaces.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_ray_across_the_plate_measures_the_wall_beside_the_bore() {
        let report = probe(
            &plate_with_a_hole(),
            &[],
            &[RayRequest {
                origin: [-100.0, 0.0, 0.0],
                direction: [1.0, 0.0, 0.0],
                max_distance: None,
            }],
            None,
        )
        .expect("the plate should probe");

        let ray = &report.rays[0];
        assert_eq!(ray.crossings.len(), 4, "two walls, four faces: {ray:?}");
        assert_eq!((ray.starts_in, ray.ends_in), (Medium::Void, Medium::Void));
        assert_eq!(ray.first_solid_mm, Some(14.0));
        assert_eq!(ray.solid_mm, 28.0);

        // Given no length, the ray still crossed the whole part: a caller that
        // omitted it meant "all the way through", not "nowhere".
        assert!(ray.max_distance_mm > 100.0);

        // The crossings name the surfaces they are on, so the four faces read
        // as plate, bore, bore, plate rather than as four positions.
        let named: Vec<_> = ray.crossings.iter().map(|c| c.surface_of.as_deref()).collect();
        assert_eq!(named, [Some("plate"), Some("bore"), Some("bore"), Some("plate")]);
    }

    /// A blind port down Z meeting a gallery along X — the manifold of
    /// docs/PERCEPTION.md §3, where a model read two *overlapping* z-intervals
    /// as two adjacent ones and invented a millimetre of material inside a span
    /// its own ray had measured as void.
    ///
    /// The measurement that settles it is transverse, at the gallery's own
    /// height, and what settles it is the *name*: if the port and the gallery
    /// did not meet, the void there would be the gallery's alone.
    fn manifold() -> Doc {
        doc(serde_json::json!({
            "root": 6,
            "nodes": [
                { "op": "cuboid", "size": { "x": 60, "y": 30, "z": 30 }, "tag": "block" },
                // Ø10 port from the top face down to z = -5, at x = -20.
                { "op": "cylinder", "r": 5, "h": 25 },
                { "op": "translate", "child": 1, "by": { "x": -20, "y": 0, "z": 7.5 },
                  "tag": "port" },
                // Ø8 gallery straight through along X, on the mid-plane.
                { "op": "cylinder", "r": 4, "h": 80 },
                { "op": "rotate", "child": 3, "axis": { "x": 0, "y": 1, "z": 0 },
                  "degrees": 90, "tag": "gallery" },
                { "op": "difference", "base": 0, "tools": [2, 4], "blend": 0 },
                { "op": "translate", "child": 5, "by": { "x": 0, "y": 0, "z": 0 } },
            ],
        }))
    }

    #[test]
    #[ignore = "needs the kernel worker"]
    fn crossings_tell_two_voids_that_meet_apart() {
        let report = probe(
            &manifold(),
            &[],
            &[RayRequest {
                // Across the part at the port's x and the gallery's height.
                origin: [-20.0, -40.0, 0.0],
                direction: [0.0, 1.0, 0.0],
                max_distance: None,
            }],
            None,
        )
        .expect("the manifold should probe");

        let ray = &report.rays[0];
        let named: Vec<_> = ray
            .crossings
            .iter()
            .map(|c| (c.surface_of.as_deref(), c.into))
            .collect();
        assert_eq!(
            named,
            [
                (Some("block"), Medium::Material),
                // The void at the gallery's height is bounded by the *port*, so
                // the port reaches this far down: they meet. Read, not deduced.
                (Some("port"), Medium::Void),
                (Some("port"), Medium::Material),
                (Some("block"), Medium::Void),
            ],
            "{:?}",
            ray.crossings
        );

        // And it is the port's Ø10, not the gallery's Ø8 — the arithmetic the
        // name saves a caller from having to do.
        let void = ray.crossings[2].distance_mm - ray.crossings[1].distance_mm;
        assert_eq!(void, 10.0);
    }

    /// The manifold's thinnest wall is the 5 mm left outboard of the port —
    /// the block runs to x = -30 and the Ø10 port at x = -20 takes it to -25.
    /// Nothing asked about that wall; the sweep is what found it, which is the
    /// difference between this and `probe_part`.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_thinnest_wall_is_found_without_being_asked_about() {
        let report = wall_thickness(&manifold(), Some(6.0), None, None)
            .expect("the manifold should measure");

        let thinnest = report.thinnest.expect("a thinnest place");
        // A sampled minimum: exact at its own point, which sits within a
        // sample of the port's outboard generator, where the wall is 5.000.
        assert!(
            (thinnest.thickness_mm - 5.0).abs() < 1e-3,
            "thinnest measured {} mm, expected 5: {thinnest:?}",
            thinnest.thickness_mm
        );

        // Named at both ends, which is what makes it a wall rather than a pair
        // of coordinates. Either face may be the one the ray started from.
        let named = {
            let mut n = [
                thinnest.surface_of.as_deref(),
                thinnest.opposite_surface_of.as_deref(),
            ];
            n.sort();
            n
        };
        assert_eq!(named, [Some("block"), Some("port")], "{thinnest:?}");

        assert!(report.below_threshold > 0);
        assert!(report.samples > 500, "only {} samples", report.samples);
        assert!(report.note.contains("exact solid"));
    }

    /// A 30 × 30 × 8 plate with its top edges rounded at r = 2 is an 8 mm
    /// plate. A ray sweep read it as 7.08 from lines leaving the underside
    /// through the round at a slant; the ball that fits is 8 wherever a wall
    /// is, and the round reads as an edge.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_rounded_plate_is_as_thick_as_the_plate() {
        let treated = doc(serde_json::json!({
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 30, "y": 30, "z": 8 }, "tag": "body" },
                { "op": "fillet", "child": 0, "radius": 2, "selector": ">Z" },
            ],
        }));

        let report = wall_thickness(&treated, Some(7.9), None, None).expect("it should measure");
        let thinnest = report.thinnest.expect("a thinnest place");
        assert!((thinnest.thickness_mm - 8.0).abs() < 1e-3, "{thinnest:?}");
        assert_eq!(thinnest.kind, ThinKind::Wall, "{thinnest:?}");
        assert_eq!(report.below_threshold, 0, "{:?}", report.thin_spots);
        assert!(report.thin_spots.iter().all(|s| s.kind == ThinKind::Edge));
    }

    /// Nothing a transport serialises carries an f32's rounding error widened
    /// into f64 digits. Asserted on the JSON rather than on the struct, because
    /// the defect only exists in the text: the f64 is a perfectly good number
    /// and `serde_json` is right to print all of it.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_reply_carries_no_digits_the_kernel_did_not_measure() {
        let doc = plate_with_a_hole();
        let json = serde_json::to_string(
            &probe(
                &doc,
                &[[0.0, 0.0, 0.0], [19.0, 0.0, 0.0]],
                &[RayRequest {
                    origin: [-100.0, 0.0, 0.0],
                    direction: [1.0, 0.0, 0.0],
                    max_distance: None,
                }],
                None,
            )
            .expect("the plate should probe"),
        )
        .expect("serialising");

        let long: Vec<&str> = json
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|t| t.split('.').nth(1).is_some_and(|d| d.len() > 6))
            .collect();
        assert!(long.is_empty(), "un-rounded values in the reply: {long:?}");

        // And the values are still right, not merely short. The plate is 40
        // across with a Ø12 bore, so from x = -100 the ray crosses at x = -20,
        // -6, 6, 20, and the wall it enters is 14 mm.
        assert!(json.contains("\"first_solid_mm\":14.0"), "{json}");
        assert!(json.contains("\"point\":[-6.0,0.0,0.0]"), "{json}");
    }

    #[test]
    fn a_threshold_that_is_not_a_length_is_refused_by_name() {
        let err = wall_thickness(&plate_with_a_hole(), Some(0.0), None, None).unwrap_err();
        assert!(err.contains("threshold_mm"), "{err}");
    }

    /// A ray down the bore finds nothing, and says nothing rather than failing.
    /// "Does this hole go all the way through" is the question, and an empty
    /// crossing list is the answer to it.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_ray_down_the_bore_finds_no_material() {
        let report = probe(
            &plate_with_a_hole(),
            &[[0.0, 0.0, 0.0], [0.0, 0.0, 100.0]],
            &[RayRequest {
                origin: [0.0, 0.0, -100.0],
                direction: [0.0, 0.0, 1.0],
                max_distance: None,
            }],
            None,
        )
        .expect("the plate should probe");

        assert!(report.rays[0].crossings.is_empty());
        assert_eq!(report.rays[0].solid_mm, 0.0);

        // The centre of the bore is 6mm from its wall; a point well clear of
        // the part is far from everything. Both in void, which is the word
        // answering the question on its own.
        assert_eq!(report.points[0].medium, Medium::Void);
        assert_eq!(report.points[1].medium, Medium::Void);
        assert_eq!(report.points[0].distance_mm, 6.0);
        assert_eq!(report.points[0].nearest[0].abs(), 6.0);
    }

    /// A distance near a rounded edge is the distance to the round. Inside a
    /// 20 mm cube whose top edges are filleted at r = 3, the point (8, 0, 9)
    /// is 1 mm from where the sharp top face would be and 2 from the side —
    /// and 3 − √5 = 0.764 from the fillet's arc, centred at (7, 0, 7). The
    /// old field reported the sharp corner's 1 and named the fillet it had
    /// dropped; this reports 0.764 and has nothing to name.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_distance_near_a_fillet_is_measured_to_the_fillet() {
        let treated = doc(serde_json::json!({
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 20 } },
                { "op": "fillet", "child": 0, "radius": 3, "selector": ">Z" },
            ],
        }));

        let report = probe(&treated, &[[8.0, 0.0, 9.0]], &[], None).expect("the cube should probe");
        let p = &report.points[0];
        assert_eq!(p.medium, Medium::Material);
        // To the micron, which is what the reply is rounded to.
        let expected = -(3.0 - 5.0f64.sqrt());
        assert!((p.distance_mm - expected).abs() < 1e-3, "{p:?}, expected {expected}");
    }

    #[test]
    fn a_probe_with_nothing_to_measure_says_what_to_pass() {
        let error = probe(&plate_with_a_hole(), &[], &[], None).expect_err("nothing was asked");
        assert!(
            error.contains("points") && error.contains("rays"),
            "the refusal must name both, got: {error}"
        );
    }

    #[test]
    fn an_unknown_view_lists_the_ones_that_exist() {
        let error = parse_views(&["isometric".to_string()]).expect_err("not a view name");
        assert!(
            error.contains("isometric") && error.contains("iso") && error.contains("front"),
            "the refusal must name the alternatives, got: {error}"
        );
    }

    /// A treatment the root does not reach was never built. Offering it as
    /// something to inspect sends a caller to look at geometry that is not in
    /// the part.
    #[test]
    fn a_treatment_the_root_does_not_reach_is_not_reported() {
        let treatments = treatments(&doc(serde_json::json!({
            "root": 0,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "fillet", "child": 0, "radius": 2, "selector": ">Z" },
            ],
        })), &[]);

        assert!(
            treatments.is_empty(),
            "a fillet outside the root's dependencies is not in the part: {treatments:?}"
        );
    }

    /// The hash every reply identifies its script by: twelve hex digits of
    /// SHA-256, the same digits an OnScreen reply gives for the same text.
    #[test]
    fn a_script_is_identified_by_twelve_hex_digits_of_its_sha256() {
        assert_eq!(script_sha256("return box(1,1,1);"), "95bebadc1faf");
        assert_eq!(script_sha256("").len(), 12);
    }

    /// The saved text is what `project` builds; the screen is `@session`,
    /// and only when something is on it.
    #[test]
    fn a_project_resolves_to_its_saved_text_and_the_session_to_the_screen() {
        crate::projects::tests::scoped(|_| {
            crate::session::tests::scoped(|| {
                crate::projects::create("tray", "return box(1,1,1);").unwrap();
                let saved = resolve_script(None, Some("tray"), &[], None).unwrap();
                assert_eq!((saved.script.as_str(), saved.project.as_deref(), saved.edits_applied), ("return box(1,1,1);", Some("tray"), 0));
                let missing = resolve_script(None, Some("nothing-here"), &[], None).err().unwrap();
                assert!(missing.contains("nothing-here"), "{missing}");

                let empty = resolve_script(None, Some(SESSION), &[], None).err().unwrap();
                assert!(empty.starts_with("nothing is on the user's screen yet"), "{empty}");
                crate::session::push(Some("tray".into()), "return box(2,2,2);".into(), "tab-a".into(), None);
                let screen = resolve_script(None, Some(SESSION), &[Edit { old: "2,2,2".into(), new: "3,3,3".into() }], None).unwrap();
                assert_eq!(screen.script, "return box(3,3,3);");
                assert_eq!(screen.before, "return box(2,2,2);");
                assert_eq!(screen.project.as_deref(), Some(SESSION));
                assert_eq!(screen.edits_applied, 1);
                assert_eq!(crate::session::get().script, "return box(2,2,2);", "resolving writes nothing");
                assert_eq!(crate::projects::read("tray").unwrap(), "return box(1,1,1);");

                let sent = resolve_script(Some("return box(4,4,4);"), None, &[], None).unwrap();
                assert_eq!((sent.script.as_str(), sent.project), ("return box(4,4,4);", None));
                let stale = resolve_script(None, Some(SESSION), &[], Some("000000000000")).err().unwrap();
                assert!(stale.contains("get_session"), "{stale}");
            })
        })
    }
}
