//! The part packed for the chat viewer: the mesh as a walk over its triangles
//! and the edges as steps along them (`mesh_walk.rs`), what else the page reads
//! as zstd JSON, and whether it fits inline in open_project's reply. Served
//! through `mcp.rs`'s `open_project` and `view_part`.

use crate::{in_pieces, mcp::located, mesh_walk, service};
use parcad_core::graph::Doc;
use parcad_evaluation::checks::{declared_motions, DeclaredMotion};
use parcad_evaluation::{round_dir, round_mm, round_point};
use serde::Serialize;

/// The largest mesh `view_part` sends through a chat client: a part of 1.3 million comes to
/// 1.1 MB, and today's page draws and photographs it.
pub(crate) const VIEWER_MAX_TRIANGLES: usize = 1_500_000;
/// The same as Draco, three times the bytes and read by pages never tried with more.
const VIEWER_MAX_TRIANGLES_DRACO: usize = 300_000;
/// Maximum serialized byte size of `open_project`'s inline viewer payload
/// plus structured reply before omitting `_meta["parcad/viewer"]` so the
/// viewer fetches via `view_part` instead. Leaves headroom under hosts that
/// cap stored `CallToolResult` records at 1 MiB (e.g. Antigravity).
pub(crate) const VIEWER_INLINE_MAX_BYTES: usize = 768 * 1024;

/// The kernel time the chat viewer asks for when its caller names none: no
/// one can pass open_project a timeout_s, and on a hosted server its part is
/// the only one the user sees.
pub(crate) const VIEWER_KERNEL_S: f64 = 60.0;

/// How a part's mesh is written: a page reads one of these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MeshFormat {
    /// `mesh_walk.rs`'s for the mesh and the edges, with only what today's page reads beside them.
    Drawn,
    /// The same mesh with the edges as JSON, which the pages of 0.0.74 to 0.0.79 read.
    Walk,
    /// What the pages before 0.0.74 read. ChatGPT serves the page its directory
    /// last reviewed, and any client may keep a page for a day.
    Draco,
}

impl MeshFormat {
    /// The one `view_part` was asked for: a page from before the field asks for none.
    pub(crate) fn asked(format: Option<&str>) -> Self {
        match format {
            Some(VIEWER_FORMAT) => Self::Drawn,
            Some(VIEWER_WALK_FORMAT) => Self::Walk,
            _ => Self::Draco,
        }
    }

    /// The one open_project's reply carries to `client` (`stats::client_of`).
    pub(crate) fn inline_for(client: &str) -> Self {
        if client == "chatgpt" { Self::Draco } else { Self::Drawn }
    }

    fn most_triangles(self) -> usize {
        if self == Self::Draco { VIEWER_MAX_TRIANGLES_DRACO } else { VIEWER_MAX_TRIANGLES }
    }

    /// Where open_project's reply carries it: a page finding only the other one's asks `view_part`.
    pub(crate) fn meta_key(self) -> &'static str {
        match self {
            Self::Drawn => VIEWER_DRAWN_META,
            Self::Walk => VIEWER_WALK_META,
            Self::Draco => VIEWER_META,
        }
    }
}

/// Who the viewer's part is packed for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PackedFor {
    /// The page's own `view_part`: whole wherever the viewer takes that many triangles and the client passes them on.
    ThePage,
    /// open_project's reply: at a glance where the whole is over what a reply
    /// carries, and `finer` in it then says the page can ask for the whole.
    TheReply,
}

impl PackedFor {
    fn carries(self, bytes: usize) -> bool {
        match self {
            Self::ThePage => bytes <= in_pieces::PIECE_BYTES,
            Self::TheReply => bytes + REPLY_WORDS_MAX_BYTES <= VIEWER_INLINE_MAX_BYTES,
        }
    }
}

/// Kept free of the part in open_project's reply, for the reply's own words.
const REPLY_WORDS_MAX_BYTES: usize = 32 * 1024;

/// The part `script` or `project` names, built and packed for the viewer.
pub(crate) fn viewer_mesh(
    script: Option<&str>,
    project: Option<&str>,
    variant: Option<String>,
    timeout_s: Option<f64>,
    format: MeshFormat,
    for_whom: PackedFor,
) -> Result<serde_json::Value, String> {
    let budget = service::budget(timeout_s.or(Some(VIEWER_KERNEL_S)));
    // Read before the build, so a save during it is newer than what is drawn and wakes the viewer's wait.
    let version = project.filter(|project| *project != "@session").map(crate::projects::digest).transpose()?;
    let as_it_opens = variant.is_none();
    let source = service::resolve_script(script, project, &[], None)?.in_variant(variant)?;
    let built = source.build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    let evaluated = service::evaluate_to_play(&doc, budget.kernel).map_err(|e| located(&built, &doc, e))?;
    if let (Some(project), Some(version), true) = (project, &version, as_it_opens) {
        crate::parts_page::keep_picture(project, version, &evaluated);
    }
    let whole = (evaluated.indices.len() / 3 <= format.most_triangles()).then(|| viewed(&doc, &evaluated, format)).transpose()?;
    let mut viewed = match whole {
        // Only today's page is sent a light one while the whole can be had: an older one would keep it for good.
        Some(whole) if format != MeshFormat::Drawn || for_whom.carries(json_byte_len(&whole)) => whole,
        Some(whole) => {
            let finer = for_whom == PackedFor::TheReply && PackedFor::ThePage.carries(json_byte_len(&whole));
            at_a_glance(&doc, evaluated, budget.kernel, format, finer).unwrap_or(whole)
        }
        None => at_a_glance(&doc, evaluated, budget.kernel, format, false).map_err(|e| located(&built, &doc, e))?,
    };
    viewed["script_sha256"] = serde_json::json!(service::script_sha256(&source.script));
    // What a viewer waits past to be told the part was saved again (`part_watch`); the screen's script has none.
    if let Some(version) = version {
        viewed["version"] = serde_json::json!(version);
    }
    Ok(viewed)
}

/// `evaluated` packed on a mesh made for a glance, and whether the page can have it `finer`.
fn at_a_glance(doc: &Doc, mut evaluated: service::Evaluated, budget: std::time::Duration, format: MeshFormat, finer: bool) -> Result<serde_json::Value, String> {
    let light = service::evaluate_at_a_glance(doc, budget)?;
    (evaluated.positions, evaluated.normals, evaluated.indices) = (light.positions, light.normals, light.indices);
    (evaluated.face_runs, evaluated.edges) = (light.face_runs, light.edges);
    let mut packed = viewed(doc, &evaluated, format)?;
    packed["finer"] = serde_json::json!(finer);
    Ok(packed)
}

/// How `view_part` writes a photo's scene: `parcad_photo::wire`, which the page
/// unpacks for the graphics card of whoever looks.
pub(crate) const PHOTO_FORMAT: &str = "parcad-photo/2";
const PHOTO_ZSTD_LEVEL: i32 = 6;

/// The part `project` names on a photo's stage, for the viewer to trace. What a
/// photo looks like is decided here, as for every other photo. Taken of the part
/// at a glance where the whole one's scene is more pieces than a page is sent.
pub(crate) fn viewer_photo(
    script: Option<&str>,
    project: Option<&str>,
    variant: Option<String>,
    dress: crate::photo::Dress,
    timeout_s: Option<f64>,
) -> Result<serde_json::Value, String> {
    let budget = service::budget(timeout_s.or(Some(VIEWER_KERNEL_S)));
    let source = service::resolve_script(script, project, &[], None)?.in_variant(variant)?;
    let built = source.build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    let asked = dress.on(&doc)?;
    let of = |evaluated: &service::Evaluated| {
        let (photo, _) = crate::photo::set_up(evaluated, &asked)?;
        photo_reply(&parcad_photo::world::World::of(&photo)?)
    };
    let whole = service::evaluate_to_view(&doc, budget.kernel).map_err(|e| located(&built, &doc, e))?;
    if whole.indices.len() / 3 <= VIEWER_MAX_TRIANGLES {
        if let Ok(reply) = sent_in_pieces(of(&whole)?) {
            return Ok(reply);
        }
    }
    let light = service::evaluate_at_a_glance(&doc, budget.kernel).map_err(|e| located(&built, &doc, e))?;
    sent_in_pieces(of(&light)?).map_err(|bytes| {
        let mb = |bytes: usize| bytes as f64 / 1e6;
        format!("the photo comes to {:.1} MB, over the {:.1} MB sent to a chat; hide some bodies and take it again", mb(bytes), mb(PHOTO_MAX_BYTES))
    })
}

/// The longest scene a page is sent, over all its pieces.
const PHOTO_MAX_BYTES: usize = in_pieces::PIECE_BYTES * in_pieces::MOST_PIECES;

/// `reply` with the first piece of its scene, and in `rest` how to ask for the others; or how long the scene is, where that is too long.
fn sent_in_pieces(mut reply: serde_json::Value) -> Result<serde_json::Value, usize> {
    let serde_json::Value::String(scene) = reply["scene"].take() else { unreachable!("photo_reply writes the scene as text") };
    if scene.len() > PHOTO_MAX_BYTES {
        return Err(scene.len());
    }
    let (piece, rest) = in_pieces::first(scene);
    reply["scene"] = piece.into();
    if let Some(rest) = rest {
        reply["rest"] = serde_json::json!(rest);
    }
    Ok(reply)
}

fn photo_reply(world: &parcad_photo::world::World) -> Result<serde_json::Value, String> {
    let (layout, bytes) = world.written();
    let packed = zstd::encode_all(bytes.as_slice(), PHOTO_ZSTD_LEVEL).map_err(|e| format!("compressing the photo's scene: {e}"))?;
    let base64 = |bytes: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    Ok(serde_json::json!({
        "format": PHOTO_FORMAT,
        "still": base64(&world.parts().0),
        "sky_turns": world.sky.turns,
        "layout": layout,
        "scene": base64(&packed),
        "offers": crate::photo::dresses(),
    }))
}

/// An evaluation packed for the viewer: its mesh in `format`, and what else
/// the page reads as zstd JSON.
pub(crate) fn viewed(doc: &Doc, evaluated: &service::Evaluated, format: MeshFormat) -> Result<serde_json::Value, String> {
    let triangles = evaluated.indices.len() / 3;
    let most = format.most_triangles();
    if triangles > most {
        return Err(format!(
            "the part meshes to {triangles} triangles, more than the {most} the chat \
             viewer sends; open it in the ParCAD window with set_script instead"
        ));
    }
    let header = match format {
        MeshFormat::Drawn => serde_json::to_vec(&DrawnHeader::of(doc, evaluated)),
        MeshFormat::Walk | MeshFormat::Draco => serde_json::to_vec(&ViewedHeader {
            edges: &evaluated.edges,
            faces: &evaluated.faces,
            snapshot: &evaluated.snapshot,
            measuring: &evaluated.measuring,
        }),
    }
    .map_err(|e| format!("serialising the part for the viewer: {e}"))?;
    let header = zstd::encode_all(header.as_slice(), VIEWER_ZSTD_LEVEL)
        .map_err(|e| format!("compressing the part for the viewer: {e}"))?;
    let base64 = |bytes: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let (positions, normals, indices, face_runs) = (&evaluated.positions, &evaluated.normals, &evaluated.indices, &evaluated.face_runs);
    Ok(match format {
        MeshFormat::Drawn | MeshFormat::Walk => {
            let grid = mesh_walk::Grid::over(positions);
            let packed = |bytes: Vec<u8>| {
                zstd::encode_all(bytes.as_slice(), VIEWER_MESH_ZSTD_LEVEL).map_err(|e| format!("compressing the part's mesh for the viewer: {e}"))
            };
            let mesh = packed(mesh_walk::walk(&grid, positions, normals, indices, face_runs))?;
            if format == MeshFormat::Walk {
                return Ok(serde_json::json!({ "format": VIEWER_WALK_FORMAT, "header": base64(&header), "mesh": base64(&mesh) }));
            }
            let lines = packed(mesh_walk::lines(&grid, evaluated.edges.iter().map(|edge| edge.points.as_slice())))?;
            serde_json::json!({ "format": VIEWER_FORMAT, "header": base64(&header), "mesh": base64(&mesh), "lines": base64(&lines) })
        }
        MeshFormat::Draco => {
            let mesh = draco_mesh(positions, normals, indices, face_runs)?;
            serde_json::json!({ "format": VIEWER_DRACO_FORMAT, "header": base64(&header), "draco": base64(&mesh) })
        }
    })
}

/// Draco reorders triangles, and the viewport colours and picks faces by runs
/// of them, so each vertex carries its kernel face number as a generic
/// attribute: the tessellation never shares a vertex between two faces.
pub(crate) fn draco_mesh(
    positions: &[f32],
    normals: &[f32],
    indices: &[u32],
    face_runs: &[parcad_occt::protocol::FaceRun],
) -> Result<Vec<u8>, String> {
    use draco_core::{DataType, EncoderBuffer, EncoderOptions, GeometryAttributeType, Mesh, MeshEncoder, PointAttribute};
    let points = positions.len() / 3;
    let mut face_of = vec![0u32; points];
    for run in face_runs {
        for &vertex in &indices[run.start as usize * 3..(run.start + run.count) as usize * 3] {
            face_of[vertex as usize] = run.face;
        }
    }
    let attribute = |kind, components, data_type, bytes: Vec<u8>| {
        let mut attribute = PointAttribute::new();
        attribute.init(kind, components, data_type, false, points);
        attribute.buffer_mut().write(0, &bytes);
        attribute
    };
    let floats = |values: &[f32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let mut mesh = Mesh::new();
    mesh.add_attribute(attribute(GeometryAttributeType::Position, 3, DataType::Float32, floats(positions)));
    mesh.add_attribute(attribute(GeometryAttributeType::Normal, 3, DataType::Float32, floats(normals)));
    let faces = face_of.iter().flat_map(|f| f.to_le_bytes()).collect();
    mesh.add_attribute(attribute(GeometryAttributeType::Generic, 1, DataType::Uint32, faces));
    mesh.set_num_faces(indices.len() / 3);
    mesh.set_faces_from_flat_indices(indices);

    let mut options = EncoderOptions::new();
    options.set_global_int("encoding_speed", VIEWER_DRACO_SPEED);
    options.set_global_int("decoding_speed", VIEWER_DRACO_SPEED);
    options.set_attribute_int(0, "quantization_bits", 14);
    options.set_attribute_int(1, "quantization_bits", 10);
    let mut encoder = MeshEncoder::new();
    encoder.set_mesh(mesh);
    let mut buffer = EncoderBuffer::new();
    encoder
        .encode(&options, &mut buffer)
        .map_err(|e| format!("encoding the part's mesh for the viewer: {e:?}"))?;
    Ok(buffer.data().to_vec())
}

/// Level 3: level 19 is a sixth smaller and forty times slower.
pub(crate) const VIEWER_ZSTD_LEVEL: i32 = 3;
/// Speed 4 measured smallest on every mesh `draco-core` was tried on.
pub(crate) const VIEWER_DRACO_SPEED: i32 = 4;
/// Level 9: a few milliseconds more than 3 on the largest part, and 1-4 % smaller.
pub(crate) const VIEWER_MESH_ZSTD_LEVEL: i32 = 9;
/// `app/src/viewer/main.ts` asks for it by this name.
pub(crate) const VIEWER_FORMAT: &str = "parcad-mesh/4";
pub(crate) const VIEWER_WALK_FORMAT: &str = "parcad-mesh/3";
pub(crate) const VIEWER_DRACO_FORMAT: &str = "parcad-mesh/2";
/// Zero-allocation byte counter for serialized JSON sizing.
pub(crate) struct ByteCount(usize);

impl std::io::Write for ByteCount {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn json_byte_len(value: &serde_json::Value) -> usize {
    let mut counter = ByteCount(0);
    if serde_json::to_writer(&mut counter, value).is_ok() {
        counter.0
    } else {
        usize::MAX
    }
}

/// Zero-allocation byte counter for a JSON value serialized inside a JSON string literal.
pub(crate) struct EscapedByteCount(usize);

impl std::io::Write for EscapedByteCount {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for &byte in buf {
            let extra = match byte {
                b'"' | b'\\' | 0x08 | 0x0c | b'\n' | b'\r' | b'\t' => 2,
                0x00..=0x1f => 6,
                _ => 1,
            };
            self.0 = self.0.saturating_add(extra);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn json_escaped_string_byte_len(value: &serde_json::Value) -> usize {
    let mut counter = EscapedByteCount(2);
    if serde_json::to_writer(&mut counter, value).is_ok() {
        counter.0
    } else {
        usize::MAX
    }
}

/// Whether `reply` and `_meta[VIEWER_META]` fit inside the inline budget.
/// `CallToolResult::structured` also sends `reply` JSON-encoded inside
/// `content[0].text`, so measure both the object and its escaped string copy
/// plus envelope headroom without allocating temporary buffers.
pub(crate) fn inline_viewer_fits(reply: &serde_json::Value, viewer: &serde_json::Value) -> bool {
    let reply_bytes = json_byte_len(reply);
    let viewer_bytes = json_byte_len(viewer);
    let escaped_text_bytes = json_escaped_string_byte_len(reply);
    reply_bytes
        .saturating_add(escaped_text_bytes)
        .saturating_add(viewer_bytes)
        .saturating_add(256)
        <= VIEWER_INLINE_MAX_BYTES
}

/// Why `part` did not go with open_project's reply, as the reply and the page say it.
pub(crate) fn too_large_inline(part: &serde_json::Value) -> String {
    let kb = |bytes: usize| bytes.div_ceil(1024);
    format!("the part is {} KB packed, and a chat reply carries {} KB", kb(json_byte_len(part)), kb(VIEWER_INLINE_MAX_BYTES))
}

/// Where the reply says `{ why }` a part did not go with it, for the page to say if its own call for the part fails too.
pub(crate) const VIEWER_APART_META: &str = "parcad/apart";
/// Where open_project's reply carries the packed part to the viewer: `_meta`
/// reaches the page and not the model, and a host that does not proxy the
/// page's own tool calls (Claude's Code tab) still draws it.
pub(crate) const VIEWER_DRAWN_META: &str = "parcad/drawn";
/// The same for a page of 0.0.74 to 0.0.79.
pub(crate) const VIEWER_WALK_META: &str = "parcad/part";
/// The same for a page that reads Draco; `{ error }` goes here for every page.
pub(crate) const VIEWER_META: &str = "parcad/viewer";

/// What today's page reads of a part beside its mesh, and nothing else: a
/// reply is inline only while it is small, and a part of many bodies says more
/// of its pairs and its checks than of its shape.
#[derive(Serialize)]
struct DrawnHeader<'a> {
    edges: Vec<DrawnEdge<'a>>,
    faces: Vec<DrawnFace<'a>>,
    snapshot: DrawnSnapshot<'a>,
    /// The motions the script's checks declare, for a slider each where `snapshot.checks` is not judged yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    motions: Vec<DeclaredMotion>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    measuring: &'a [parcad_evaluation::Pending],
}

/// An edge without its points, which are in `lines`.
#[derive(Serialize)]
struct DrawnEdge<'a> {
    id: &'a str,
    center: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<[f64; 3]>,
    length_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    tangent: bool,
}

#[derive(Serialize)]
struct DrawnFace<'a> {
    area_mm2: f64,
    centroid: [f64; 3],
    surface: DrawnSurface<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<&'a parcad_core::graph::Material>,
}

#[derive(Serialize)]
struct DrawnSurface<'a> {
    kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
}

#[derive(Serialize)]
struct DrawnSnapshot<'a> {
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_mm3: Option<f64>,
    named_bodies: Vec<DrawnBody<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mechanism: Option<&'a parcad_evaluation::checks::MechanismPath>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    movements: &'a [parcad_evaluation::checks::MechanismPath],
    #[serde(skip_serializing_if = "Option::is_none")]
    checks: Option<DrawnChecks<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    print_layout: Option<&'a parcad_evaluation::print_layout::PrintLayout>,
}

#[derive(Serialize)]
struct DrawnBody<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reference: bool,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    group: &'a [String],
}

/// The judged motions, for a slider each and a mark where one fails.
#[derive(Serialize)]
struct DrawnChecks<'a> {
    motions: &'a [parcad_evaluation::checks::MotionReport],
    mechanism: &'a [parcad_evaluation::checks::MechanismReport],
}

impl<'a> DrawnHeader<'a> {
    fn of(doc: &Doc, evaluated: &'a service::Evaluated) -> Self {
        let snapshot = &evaluated.snapshot;
        let checks = snapshot.verdicts.checks.as_ref();
        Self {
            edges: evaluated
                .edges
                .iter()
                .map(|edge| DrawnEdge {
                    id: &edge.id,
                    center: round_point(edge.center.map(f64::from)),
                    direction: edge.direction.map(|d| round_dir(d.map(f64::from))),
                    length_mm: round_mm(edge.length_mm.into()),
                    body: edge.body.as_deref(),
                    tangent: edge.tangent,
                })
                .collect(),
            faces: evaluated
                .faces
                .iter()
                .map(|face| DrawnFace {
                    area_mm2: round_mm(face.area_mm2),
                    centroid: round_point(face.centroid),
                    surface: DrawnSurface {
                        kind: &face.surface.kind,
                        direction: face.surface.direction.map(round_dir),
                        radius: face.surface.radius.map(round_mm),
                    },
                    body: face.body.as_deref(),
                    material: face.material.as_ref(),
                })
                .collect(),
            snapshot: DrawnSnapshot {
                bounds_min: snapshot.bounds_min,
                bounds_max: snapshot.bounds_max,
                volume_mm3: snapshot.volume_mm3,
                named_bodies: snapshot.named_bodies.iter().map(|body| DrawnBody { name: &body.name, reference: body.reference, group: &body.group }).collect(),
                mechanism: snapshot.mechanism.as_ref(),
                movements: &snapshot.movements,
                checks: checks.map(|checks| DrawnChecks { motions: &checks.motions, mechanism: &checks.mechanism }),
                print_layout: snapshot.print_layout.as_ref(),
            },
            motions: if checks.is_none() { declared_motions(doc) } else { Vec::new() },
            measuring: &evaluated.measuring,
        }
    }
}

/// The window's whole reply, for a page of 0.0.79 or before.
#[derive(Serialize)]
pub(crate) struct ViewedHeader<'a, E: Serialize, F: Serialize, S: Serialize> {
    edges: &'a [E],
    faces: &'a [F],
    snapshot: &'a S,
    /// What the snapshot does not say yet, for a part drawn before it was
    /// measured: its volume is then the mesh's, which the viewer does not show.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    measuring: &'a [parcad_evaluation::Pending],
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ChatGPT serves the page its directory last reviewed, which reads Draco
    /// and asks for no format; that page keeps drawing until a newer one passes.
    #[test]
    fn a_page_from_before_the_walk_is_still_sent_draco() {
        assert_eq!(MeshFormat::asked(None), MeshFormat::Draco);
        assert_eq!(MeshFormat::asked(Some("parcad-mesh/3")), MeshFormat::Walk);
        assert_eq!(MeshFormat::asked(Some("parcad-mesh/4")), MeshFormat::Drawn);
        let chatgpt = MeshFormat::inline_for(crate::stats::client_of(None, Some("openai-mcp/1.0.0")));
        assert_eq!((chatgpt, chatgpt.meta_key()), (MeshFormat::Draco, "parcad/viewer"));
        let claude = MeshFormat::inline_for(crate::stats::client_of(Some("claude-ai"), None));
        assert_eq!((claude, claude.meta_key()), (MeshFormat::Drawn, "parcad/drawn"));
    }

    /// The chat viewer draws a part before it is measured and says which
    /// figures are still the mesh's, and waits a little for a part whose fail
    /// marks read judged checks: the lever's `pushes` check opens at drive 1,
    /// and its card marks it there. The print check, which no page reads, it never waits for.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_viewer_draws_first_unless_a_check_moves_a_body() {
        crate::projects::tests::scoped(|_| {
            let _cache = service::tests::own_build_cache(&[&crate::tenant::current()]);
            let header = |script: &str| {
                let viewed = viewer_mesh(Some(script), None, None, None, MeshFormat::Walk, PackedFor::ThePage).expect("the part should build");
                let packed = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, viewed["header"].as_str().unwrap()).unwrap();
                serde_json::from_slice::<serde_json::Value>(&zstd::decode_all(packed.as_slice()).unwrap()).unwrap()
            };
            let drawn = header("return { a: box(10, 10, 10), b: box(10, 10, 10).at(20, 0, 0) };");
            assert_eq!(drawn["measuring"][0]["field"], "volume_mm3", "{}", drawn["measuring"]);
            let lever = header(include_str!("../../../eval/scripts/lever-push-opens.js"));
            assert_eq!(lever["measuring"], serde_json::json!([{ "field": "print_check" }]));
            let failing: Vec<&serde_json::Value> = lever["snapshot"]["checks"]["mechanism"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|report| report["verdict"] == "failed")
                .map(|report| &report["at_drive"])
                .collect();
            assert_eq!(failing, [&serde_json::json!(1.0)], "{}", lever["snapshot"]["checks"]);
        });
    }

    /// A part too heavy for the reply goes in it with fewer triangles, and
    /// says that the page can ask for the whole; the build kept for everyone
    /// else stays as fine as it was.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn the_viewer_is_sent_a_heavy_part_at_a_glance() {
        crate::projects::tests::scoped(|_| {
            let _cache = service::tests::own_build_cache(&[&crate::tenant::current()]);
            let planter = include_str!("../../../examples/twisted-planter.js").rsplit_once("return").unwrap().0;
            // Ribs of their own on each, so that no pot packs as another's copy.
            let script = format!("{planter}\nconst pots = {{}};\nfor (let i = 0; i < 32; i++) pots[`pot${{i}}`] = loft(levels.map((z) => star(z * (1 + i / 50), i / 40))).at(130 * i, 0, 0);\nreturn pots;");
            let viewed = |for_whom| viewer_mesh(Some(&script), None, None, None, MeshFormat::Drawn, for_whom).expect("the part should build");
            let whole = viewed(PackedFor::ThePage);
            assert!(json_byte_len(&whole) > VIEWER_INLINE_MAX_BYTES, "the case is too light: {}", json_byte_len(&whole));
            let glance = viewed(PackedFor::TheReply);
            assert!(json_byte_len(&glance) < VIEWER_INLINE_MAX_BYTES, "{}", json_byte_len(&glance));
            assert_eq!(glance["finer"], true);
            assert!(whole["finer"].is_null());
            assert_eq!(viewed(PackedFor::ThePage)["mesh"], whole["mesh"], "a glance changed the kept mesh");
        });
    }

    /// A bent sheet 12 mm across, printed lying: a flat to lay lines on, a slope, and between them an edge to soften.
    fn bent_sheet() -> parcad_photo::Body {
        let along = [([0.0, 5.0], [0.0, 1.0]), ([7.0, 5.0], [0.0, 1.0]), ([7.0, 5.0], [0.6, 0.8]), ([12.0, 1.25], [0.6, 0.8])];
        let mut body = parcad_photo::Body {
            name: "sheet".into(),
            layers: Some(parcad_photo::Layers { up: [0.0, 0.0, 1.0], bed_mm: 0.0, height_mm: 0.2 }),
            ..Default::default()
        };
        for y in [0.0f32, 5.0] {
            for ([x, z], [nx, nz]) in along {
                body.positions.extend([x, y, z]);
                body.normals.extend([nx, 0.0, nz]);
            }
        }
        body.indices = vec![0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6];
        body
    }

    /// What `app/src/viewer/photo.test.ts` unpacks into the same buffers.
    #[test]
    fn agrees_with_the_shared_photo() {
        use parcad_photo::world::World;
        let (scene, view) = (parcad_photo::Scene::Studio, parcad_photo::View::default());
        let photo = parcad_photo::Photo { scene, view, eye: None, width: 64, height: 32, samples: 1, bodies: vec![bent_sheet()] };
        let mut world = World::of(&photo).unwrap();
        // Enough of the two long buffers to hold the format to; what they say is the photo's own business.
        world.sky.texels.truncate(6);
        world.tables.drain(4..world.distances_from - 3);
        world.distances_from = 7;
        world.tables.truncate(40);
        let mut packed = photo_reply(&world).unwrap();
        packed["offers"] = serde_json::Value::Null;
        let of = |t: &[[f32; 4]; 3]| t.iter().flatten().copied().collect::<Vec<f32>>();
        let shared = serde_json::json!({
            "packed": packed,
            "triangles": world.triangles.iter().map(of).collect::<Vec<_>>(),
            "normals": world.normals.iter().map(|n| n.to_vec()).collect::<Vec<_>>(),
            "materials": world.materials.iter().flatten().flatten().collect::<Vec<_>>(),
            "quads": world.quads.iter().flatten().flatten().collect::<Vec<_>>(),
            "sky": world.sky.texels,
            "tables": world.tables.iter().flatten().collect::<Vec<_>>(),
        });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/viewer-photo.json");
        if std::env::var_os("PARCAD_RECORD").is_some() {
            std::fs::write(path, format!("{shared}\n")).unwrap();
        }
        let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        // Both through text, which may keep a number to its last digit but one.
        let shared: serde_json::Value = serde_json::from_str(&shared.to_string()).unwrap();
        for part in ["layout", "scene"] {
            assert_eq!(
                recorded["packed"][part], shared["packed"][part],
                "the photo is written another way: change app/src/viewer/photo.ts and PHOTO_FORMAT with it, then record with PARCAD_RECORD=1"
            );
        }
    }
}
