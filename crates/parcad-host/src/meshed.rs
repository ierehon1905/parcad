//! Binary wire packing for [`service::Evaluated`].
//!
//! A large assembly or pleated surface has millions of triangles that JSON
//! would spell out digit by digit (~100–190 MB of text). Every transport that
//! hands an evaluation to the frontend — ParCAD web (`page.rs`), HTTP with
//! `Accept: application/octet-stream` (`http.rs`), and the desktop Tauri IPC
//! command (`app/src-tauri`) — shares this one layout:
//!
//! - 4 little-endian `u32` lengths: JSON byte length, then element counts of
//!   `positions`, `normals`, and `indices`
//! - UTF-8 JSON of `Evaluated` with those three arrays empty
//! - 0..3 ASCII space bytes so the binary section starts on a 4-byte boundary
//! - raw little-endian `f32` `positions`, `f32` `normals`, and `u32` `indices`

use crate::service;

pub const CONTENT_TYPE: &str = "application/octet-stream";

/// Pack `evaluated` into the shared binary `meshed` buffer.
pub fn pack(mut evaluated: service::Evaluated) -> Result<Vec<u8>, String> {
    let positions = std::mem::take(&mut evaluated.positions);
    let normals = std::mem::take(&mut evaluated.normals);
    let indices = std::mem::take(&mut evaluated.indices);
    let text = serde_json::to_vec(&evaluated).map_err(|e| format!("encoding the reply: {e}"))?;
    let pad = (4 - text.len() % 4) % 4;
    let mut out = Vec::with_capacity(
        16 + text.len() + pad + 4 * (positions.len() + normals.len() + indices.len()),
    );
    for len in [text.len(), positions.len(), normals.len(), indices.len()] {
        out.extend_from_slice(&(len as u32).to_le_bytes());
    }
    out.extend_from_slice(&text);
    out.resize(out.len() + pad, b' ');
    positions
        .iter()
        .chain(&normals)
        .for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    indices
        .iter()
        .for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_writes_aligned_header_json_and_raw_arrays() {
        let doc = service::parse_graph(serde_json::json!({
            "units": "mm",
            "root": 0,
            "nodes": [{ "op": "cuboid", "size": { "x": 1, "y": 1, "z": 1 } }]
        }))
        .unwrap();
        let positions: Vec<f32> = (0..8u32)
            .flat_map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32])
            .collect();
        let normals = vec![0.0_f32; positions.len()];
        let indices = vec![
            0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4,
            6, 1, 3, 5, 3, 7, 5,
        ];
        let success: parcad_occt::Success = serde_json::from_value(serde_json::json!({
            "positions": positions,
            "normals": normals,
            "indices": indices,
            "deflection_mm": 0.01,
            "edges": [],
            "topology": { "faces": 6, "edges": 12 },
            "timings": { "build_ms": 1, "mesh_ms": 1, "export_ms": 0 },
            "step_path": null,
            "stl_path": null
        }))
        .unwrap();
        let evaluated = parcad_evaluation::evaluated(&doc, &success, 5, false).unwrap();
        let expected_pos = evaluated.positions.clone();
        let expected_norm = evaluated.normals.clone();
        let expected_idx = evaluated.indices.clone();

        let bytes = pack(evaluated).unwrap();
        let u32_at = |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let text_len = u32_at(0);
        let pos_len = u32_at(4);
        let norm_len = u32_at(8);
        let idx_len = u32_at(12);
        assert_eq!((pos_len, norm_len, idx_len), (expected_pos.len(), expected_norm.len(), expected_idx.len()));

        let json: serde_json::Value = serde_json::from_slice(&bytes[16..16 + text_len]).unwrap();
        assert_eq!(json["positions"], serde_json::json!([]));
        assert_eq!(json["normals"], serde_json::json!([]));
        assert_eq!(json["indices"], serde_json::json!([]));
        assert_eq!(json["snapshot"]["volume_mm3"], 1.0);

        let aligned = 16 + text_len.div_ceil(4) * 4;
        assert_eq!(aligned % 4, 0);
        let read_f32s = |start: usize, count: usize| -> Vec<f32> {
            bytes[start..start + 4 * count]
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect()
        };
        let pos_start = aligned;
        let norm_start = pos_start + 4 * pos_len;
        let idx_start = norm_start + 4 * norm_len;
        assert_eq!(idx_start + 4 * idx_len, bytes.len());
        assert_eq!(read_f32s(pos_start, pos_len), expected_pos);
        assert_eq!(read_f32s(norm_start, norm_len), expected_norm);
        let read_idx: Vec<u32> = bytes[idx_start..idx_start + 4 * idx_len]
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(read_idx, expected_idx);
    }
}
