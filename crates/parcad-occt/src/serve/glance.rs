//! A body drawn at a glance: light enough for a chat's reply, on a mesh of its own.

use super::*;

impl MeasureCache {
    /// The body for one request: drawn afresh for a glance, measured and kept for any other.
    pub(super) fn measure_or_glance(&mut self, body: &perceive::Body, key: &Option<String>, who: &str, finish: bool, fineness: Fineness) -> Result<Measured, Response> {
        match fineness.mesh_for {
            MeshFor::Glance => self.glance(body, key, who, fineness),
            _ => self.measure(body, key, who, finish, fineness),
        }
    }

    /// The body as [`MeshFor::Glance`] draws it: its kept description on a
    /// mesh made on a bare copy, so what is kept stays as fine as it was. One
    /// whose copy does not mesh to a solid goes out as it is kept.
    fn glance(&mut self, body: &perceive::Body, key: &Option<String>, who: &str, fineness: Fineness) -> Result<Measured, Response> {
        let kept = self.measure(body, key, who, false, Fineness { mesh_for: MeshFor::Overview, ..fineness })?;
        let Ok(copy) = body.shape.bare_copy() else { return Ok(kept) };
        Ok(match draw(&body.on(&copy), who, fineness.for_shape(body.shape)) {
            Ok(coarse) if coarse.mesh.indices.len() < kept.mesh.indices.len() && coarse.faces.len() == kept.faces.len() => {
                Measured { mesh: coarse.mesh, deflection_mm: coarse.deflection_mm, edges: coarse.edges, edge_pieces: coarse.edge_pieces, ..kept }
            }
            _ => kept,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::drawn;
    use super::*;

    /// A glance is lighter, closes, numbers the same faces, and leaves the
    /// kept mesh as fine as it was for the next drawing.
    #[test]
    fn a_glance_is_lighter_and_changes_nothing_kept() {
        let doc = serde_json::json!({"units":"mm","root":0,"nodes":[
            {"op":"loft","smooth":true,"sections":(0..4).map(|i| serde_json::json!({
                "z": 20 * i, "outline": [[30 + 4 * i, 0], [0, 26], [-30, 3 * i], [0, -26 - 2 * i]],
            })).collect::<Vec<_>>()},
        ]});
        let mut cache = BuildCache::default();
        let kept = drawn(&doc, &mut cache);
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "drawing": true, "mesh_for": "glance",
        }))
        .unwrap();
        let glance = serde_json::to_value(run(request, &mut cache)).unwrap();
        assert_eq!(glance["status"], "ok", "{glance}");
        let triangles = |reply: &serde_json::Value| reply["indices"].as_array().unwrap().len() / 3;
        assert!(triangles(&glance) * 2 < triangles(&kept), "{} of {}", triangles(&glance), triangles(&kept));
        assert_eq!((&glance["faces"], &glance["topology"]), (&kept["faces"], &kept["topology"]));
        assert_eq!(glance["mesh"]["watertight"], kept["mesh"]["watertight"]);
        assert_eq!(drawn(&doc, &mut cache), kept);
    }
}
