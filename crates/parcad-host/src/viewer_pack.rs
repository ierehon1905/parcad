//! The part packed for the chat viewer: the mesh as a walk over its triangles
//! (`mesh_walk.rs`), the rest of the window's reply as zstd JSON, and whether it
//! fits inline in open_project's reply. Served through `mcp.rs`'s
//! `open_project` and `view_part`.

use crate::{mcp::located, mesh_walk, service};
use serde::Serialize;

/// The largest mesh `view_part` sends through a chat client.
pub(crate) const VIEWER_MAX_TRIANGLES: usize = 300_000;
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
    /// `mesh_walk.rs`'s, which today's page reads.
    Walk,
    /// What the pages before 0.0.74 read. ChatGPT serves the page its directory
    /// last reviewed, and any client may keep a page for a day.
    Draco,
}

impl MeshFormat {
    /// The one `view_part` was asked for: a page from before the field asks for none.
    pub(crate) fn asked(format: Option<&str>) -> Self {
        if format == Some(VIEWER_FORMAT) { Self::Walk } else { Self::Draco }
    }

    /// The one open_project's reply carries to `client` (`stats::client_of`).
    pub(crate) fn inline_for(client: &str) -> Self {
        if client == "chatgpt" { Self::Draco } else { Self::Walk }
    }

    /// Where open_project's reply carries it: a page finding only the other one's asks `view_part`.
    pub(crate) fn meta_key(self) -> &'static str {
        match self {
            Self::Walk => VIEWER_WALK_META,
            Self::Draco => VIEWER_META,
        }
    }
}

/// The part `script` or `project` names, built and packed for the viewer.
pub(crate) fn viewer_mesh(
    script: Option<&str>,
    project: Option<&str>,
    variant: Option<String>,
    timeout_s: Option<f64>,
    format: MeshFormat,
) -> Result<serde_json::Value, String> {
    let budget = service::budget(timeout_s.or(Some(VIEWER_KERNEL_S)));
    // Read before the build, so a save during it is newer than what is drawn and wakes the viewer's wait.
    let version = project.filter(|project| *project != "@session").map(crate::projects::digest).transpose()?;
    let as_it_opens = variant.is_none();
    let source = service::resolve_script(script, project, &[], None)?.in_variant(variant)?;
    let built = source.build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    let evaluated = service::evaluate_to_view(&doc, budget.kernel).map_err(|e| located(&built, &doc, e))?;
    let mut viewed = viewed(&evaluated, format)?;
    viewed["script_sha256"] = serde_json::json!(service::script_sha256(&source.script));
    // What a viewer waits past to be told the part was saved again (`part_watch`); the screen's script has none.
    if let Some(version) = version {
        viewed["version"] = serde_json::json!(version);
        if let Some(project) = project.filter(|_| as_it_opens) {
            crate::parts_page::keep_picture(project, viewed["version"].as_str().unwrap_or_default(), &evaluated);
        }
    }
    Ok(viewed)
}

/// An evaluation packed for the viewer: its mesh in `format`, and the rest of
/// the window's reply as zstd JSON.
pub(crate) fn viewed(evaluated: &service::Evaluated, format: MeshFormat) -> Result<serde_json::Value, String> {
    let triangles = evaluated.indices.len() / 3;
    if triangles > VIEWER_MAX_TRIANGLES {
        return Err(format!(
            "the part meshes to {triangles} triangles, more than the {VIEWER_MAX_TRIANGLES} the chat \
             viewer sends; open it in the ParCAD window with set_script instead"
        ));
    }
    let header = serde_json::to_vec(&ViewedHeader {
        edges: &evaluated.edges,
        faces: &evaluated.faces,
        snapshot: &evaluated.snapshot,
        measuring: &evaluated.measuring,
    })
    .map_err(|e| format!("serialising the part for the viewer: {e}"))?;
    let header = zstd::encode_all(header.as_slice(), VIEWER_ZSTD_LEVEL)
        .map_err(|e| format!("compressing the part for the viewer: {e}"))?;
    let base64 = |bytes: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let (positions, normals, indices, face_runs) = (&evaluated.positions, &evaluated.normals, &evaluated.indices, &evaluated.face_runs);
    Ok(match format {
        MeshFormat::Walk => {
            let walked = mesh_walk::walk(positions, normals, indices, face_runs);
            let mesh = zstd::encode_all(walked.as_slice(), VIEWER_MESH_ZSTD_LEVEL)
                .map_err(|e| format!("compressing the part's mesh for the viewer: {e}"))?;
            serde_json::json!({ "format": VIEWER_FORMAT, "header": base64(&header), "mesh": base64(&mesh) })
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
pub(crate) const VIEWER_FORMAT: &str = "parcad-mesh/3";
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

/// Where open_project's reply carries the packed part to the viewer: `_meta`
/// reaches the page and not the model, and a host that does not proxy the
/// page's own tool calls (Claude's Code tab) still draws it.
pub(crate) const VIEWER_WALK_META: &str = "parcad/part";
/// The same for a page that reads Draco; `{ error }` goes here for every page.
pub(crate) const VIEWER_META: &str = "parcad/viewer";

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
        let chatgpt = MeshFormat::inline_for(crate::stats::client_of(None, Some("openai-mcp/1.0.0")));
        assert_eq!((chatgpt, chatgpt.meta_key()), (MeshFormat::Draco, "parcad/viewer"));
        let claude = MeshFormat::inline_for(crate::stats::client_of(Some("claude-ai"), None));
        assert_eq!((claude, claude.meta_key()), (MeshFormat::Walk, "parcad/part"));
    }
}
