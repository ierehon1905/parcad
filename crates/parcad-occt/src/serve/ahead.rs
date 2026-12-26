//! A part's bodies built and measured side by side, before they are asked for
//! in order: `backend/ahead.rs` builds them, and each is measured where it was built.

use super::{as_floats, Fineness, MeasureCache, Measured};
use crate::backend::{self, BuildCache};
use crate::protocol::{Request, Response, DRAWN};
use parcad_core::graph::{Doc, Material};
use std::path::Path;

/// The part, and what building it measured on the way.
pub(super) fn build(doc: &Doc, cache: &mut BuildCache, request: &Request, fineness: Fineness) -> Result<(backend::BuiltPart, backend::Measured), Response> {
    let refused = |e: anyhow::Error| Response::Error { stage: "lowering the graph".into(), message: format!("{e:#}") };
    if !request.one_at_a_time {
        build_ahead(doc, cache, request, fineness).map_err(refused)?;
    }
    let (part, measured) = backend::measuring_fits(|| backend::with_reuse(cache, doc, || backend::build_part(doc)));
    Ok((part.map_err(refused)?, measured))
}

fn build_ahead(doc: &Doc, cache: &mut BuildCache, request: &Request, fineness: Fineness) -> anyhow::Result<()> {
    let materials = doc.body_materials();
    backend::build_ahead(doc, cache, &|measures, body, key| {
        if request.perceive.is_some() {
            return;
        }
        let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
        // A refusal is met again, and answered, when the bodies are read in order.
        let Ok(measured) = measures.measure(body, key, &who, !request.drawing, fineness) else { return };
        let (Some(to), Some(name)) = (&request.drawn_to, body.name) else { return };
        let Some(at) = doc.bodies().and_then(|bodies| bodies.iter().position(|named| named.name == name)) else { return };
        let material = if doc.reference_bodies().contains(&name) { Some(Material::reference()) } else { materials[at].cloned() };
        // Only a picture is lost with it: the reply carries every body.
        let _ = hand_over(to, at, name, material, &measured);
    })
}

/// Write one body's drawing for a window that is waiting for the whole part, and say where.
fn hand_over(to: &Path, at: usize, name: &str, material: Option<Material>, measured: &Measured) -> std::io::Result<()> {
    let edges: Vec<_> = measured.edges.iter().map(|(_, edge)| edge).collect();
    let json = serde_json::to_vec(&serde_json::json!({ "name": name, "material": material, "edges": edges }))?;
    let mesh = &measured.mesh;
    let positions: Vec<f32> = as_floats(&mesh.vertices).collect();
    let normals: Vec<f32> = as_floats(&mesh.normals).collect();
    let indices: Vec<u32> = mesh.indices.iter().map(|i| *i as u32).collect();
    let file = to.with_extension(at.to_string());
    std::fs::write(&file, crate::packet::meshed(&json, &positions, &normals, &indices))?;
    eprintln!("{DRAWN}{}", file.display());
    Ok(())
}

impl MeasureCache {
    /// One with nothing in it, of this one's age.
    pub(crate) fn empty_like(&self) -> Self {
        Self { generation: self.generation, ..Self::default() }
    }

    /// Move each body's measurement to the one of `to` that `whose` says its
    /// build key belongs to, for another thread to read and add to.
    pub(crate) fn hand_out(&mut self, whose: impl Fn(&str) -> Option<usize>, to: &mut [&mut Self]) {
        for (key, kept) in std::mem::take(&mut self.bodies) {
            let holder = whose(&key.1).map_or(&mut self.bodies, |at| &mut to[at].bodies);
            holder.insert(key, kept);
        }
    }

    /// Take in the bodies another thread measured.
    pub(crate) fn join(&mut self, other: Self) {
        self.bodies.extend(other.bodies);
        #[cfg(test)]
        self.measured.extend(other.measured);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// The reply to `doc`, without its timings, from a worker holding `cache`.
    fn reply(doc: &Value, cache: &mut BuildCache, one_at_a_time: bool) -> Value {
        let request = json!({"doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "one_at_a_time": one_at_a_time});
        let mut reply = serde_json::to_value(super::super::run(serde_json::from_value(request).unwrap(), cache)).unwrap();
        assert!(cache.refused.is_empty(), "a refusal kept for a request that has been answered");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// `doc` answered the same both ways, by a fresh worker and by one that has just built `before`.
    fn answered_alike(before: &Value, doc: &Value) -> Value {
        let alone = reply(doc, &mut BuildCache::default(), true);
        assert_eq!(reply(doc, &mut BuildCache::default(), false), alone, "a fresh worker");
        let mut warm = BuildCache::default();
        reply(before, &mut warm, false);
        assert_eq!(reply(doc, &mut warm, false), alone, "a warm worker");
        alone
    }

    /// A tube swept along a curve: heavy enough for a thread of its own.
    fn tube(x: f64, r: f64) -> Value {
        json!({"op":"sweep","profile":[[-r,-r],[r,-r],[r,r],[-r,r]],"spline":[{"x":x,"y":0,"z":0},{"x":x,"y":2,"z":10},{"x":x,"y":0,"z":20}]})
    }

    /// Two bodies cut from one drilled plate, which are one group; a body of
    /// two tubes joined under a rounded plate, split inside; and a peg.
    fn assembly(peg_r: f64) -> Value {
        json!({"units":"mm","root":13,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":4}},
            {"op":"cylinder","r":3,"h":10,"tag":"bore"},
            {"op":"difference","base":0,"tools":[1],"blend":0},
            {"op":"translate","child":2,"by":{"x":40,"y":0,"z":0}},
            {"op":"chamfer","child":2,"distance":0.5,"selector":"|Z"},
            tube(-4.0, 1.0),
            tube(4.0, 1.5),
            {"op":"cuboid","size":{"x":16,"y":6,"z":4},"tag":"foot"},
            {"op":"union","children":[5,6,7],"blend":0},
            {"op":"fillet","child":8,"radius":0.5,"selector":"<Z"},
            {"op":"translate","child":9,"by":{"x":0,"y":40,"z":0}},
            {"op":"cylinder","r":peg_r,"h":12,"tag":"peg"},
            {"op":"translate","child":11,"by":{"x":0,"y":0,"z":20}},
            {"op":"bodies","bodies":[{"name":"plate","child":4},{"name":"twin","child":3},{"name":"tubes","child":10},{"name":"peg","child":12}]}]})
    }

    #[test]
    fn a_part_built_side_by_side_is_the_part_built_one_body_at_a_time() {
        let whole = answered_alike(&assembly(2.0), &assembly(2.5));
        assert_eq!(whole["status"], "ok", "{whole}");
        assert_eq!(whole["bodies"].as_array().map(Vec::len), Some(4), "{}", whole["bodies"]);
    }

    /// One drilled plate returned as it is, joined to a block, and turned
    /// three ways: the first two keep faces of the plate itself.
    fn repeated(bore_r: f64) -> Value {
        let turned = |degrees: f64| json!({"op":"rotate","child":2,"axis":{"x":0,"y":0,"z":1},"degrees":degrees});
        json!({"units":"mm","root":8,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":4}},
            {"op":"cylinder","r":bore_r,"h":10,"tag":"bore"},
            {"op":"difference","base":0,"tools":[1],"blend":0},
            {"op":"cuboid","size":{"x":4,"y":4,"z":30}},
            {"op":"union","children":[2,3],"blend":0},
            turned(20.0), turned(40.0), turned(60.0),
            {"op":"bodies","bodies":[{"name":"plate","child":2},{"name":"post","child":4},{"name":"a","child":5},{"name":"b","child":6},{"name":"c","child":7}]}]})
    }

    #[test]
    fn a_shape_returned_several_times_is_the_part_built_one_body_at_a_time() {
        let whole = answered_alike(&repeated(2.0), &repeated(6.0));
        assert_eq!(whole["status"], "ok", "{whole}");
    }

    /// A mesh is written on the topology, so bodies that hold any in common
    /// are drawn on one thread; the turned copies hold none.
    #[test]
    fn bodies_that_share_topology_are_drawn_on_one_thread() {
        let doc: Doc = serde_json::from_value(repeated(6.0)).unwrap();
        let drawn = std::sync::Mutex::new(Vec::new());
        backend::build_ahead(&doc, &mut BuildCache::default(), &|_, body, _| {
            let held: std::collections::HashSet<usize> = body.shape.held_at().into_iter().collect();
            drawn.lock().unwrap().push((body.name.unwrap().to_owned(), std::thread::current().id(), held));
        })
        .unwrap();
        let mut drawn = drawn.into_inner().unwrap();
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(drawn.iter().map(|(name, ..)| name.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "plate", "post"]);
        let mut sharing = Vec::new();
        for (at, (one, its_thread, held)) in drawn.iter().enumerate() {
            for (other, thread, also) in &drawn[at + 1..] {
                if !held.is_disjoint(also) {
                    assert_eq!(its_thread, thread, "{one} and {other}");
                    sharing.push((one.as_str(), other.as_str()));
                }
            }
        }
        assert_eq!(sharing, [("plate", "post")]);
    }

    /// With no thread to be had, the one that asks does the work itself.
    #[test]
    fn a_part_is_built_where_no_thread_can_be_started() {
        let _all = crate::threads::Room::take(usize::MAX);
        assert_eq!(answered_alike(&assembly(2.0), &assembly(2.5))["status"], "ok");
    }

    /// A part of one body has nothing to build beside it but what is inside it.
    #[test]
    fn one_body_is_split_into_the_heavy_shapes_it_joins() {
        let doc = |r: f64| json!({"units":"mm","root":4,"nodes":[
            tube(-4.0, 1.0), tube(4.0, r), {"op":"cuboid","size":{"x":16,"y":6,"z":4}},
            {"op":"union","children":[0,1,2],"blend":0}, {"op":"translate","child":3,"by":{"x":0,"y":0,"z":5}}]});
        assert_eq!(answered_alike(&doc(1.0), &doc(1.5))["status"], "ok");
    }

    /// Each body handed over early is the one the reply brings: a window shows it in the part's place.
    #[test]
    fn a_body_is_handed_over_as_the_reply_has_it() {
        let to = std::env::temp_dir().join(format!("parcad-handed-over-{}.json", std::process::id()));
        let doc = assembly(2.0);
        let request = json!({"doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null, "drawn_to": to});
        let Response::Ok(whole) = super::super::run(serde_json::from_value(request).unwrap(), &mut BuildCache::default()) else { panic!("refused") };
        for (at, span) in whole.bodies.iter().enumerate() {
            let file = to.with_extension(at.to_string());
            let body = std::fs::read(&file).expect("every body of this part is built side by side");
            std::fs::remove_file(&file).unwrap();
            let number = |at: usize| u32::from_le_bytes(body[at..at + 4].try_into().unwrap());
            let [text, positions, normals, indices] = [0, 4, 8, 12].map(|at| number(at) as usize);
            let said: Value = serde_json::from_slice(&body[16..16 + text]).unwrap();
            assert_eq!(said["name"], span.name.as_str());
            assert_eq!(said["edges"].as_array().unwrap().len(), whole.edges.iter().filter(|edge| edge.body.as_deref() == Some(&span.name)).count());
            let arrays = (16 + text).next_multiple_of(4);
            assert_eq!(body.len(), arrays + 4 * (positions + normals + indices));
            let position = |corner: usize| -> [f32; 3] { std::array::from_fn(|axis| f32::from_bits(number(arrays + 4 * (3 * corner + axis)))) };
            let triangles = &whole.indices[3 * span.triangle_start..3 * (span.triangle_start + span.triangle_count)];
            assert_eq!(triangles.len(), indices);
            for (at, corner) in triangles.iter().enumerate() {
                let own = number(arrays + 4 * (positions + normals + at)) as usize;
                let corner = 3 * *corner as usize;
                assert_eq!(position(own), whole.positions[corner..corner + 3]);
            }
        }
    }

    /// Two bodies that cannot be built, the later one refused much the sooner:
    /// the refusal is the first one's, whichever thread met its own first.
    #[test]
    fn the_refusal_is_the_one_met_first_in_the_script() {
        let mut doc = assembly(2.0);
        let nodes = doc["nodes"].as_array_mut().unwrap();
        nodes[9]["expect"] = json!({"count": 77});
        nodes[11] = json!({"op":"chamfer","child":0,"distance":0.4,"selector":"|Z","expect":{"count": 88}});
        let refusal = answered_alike(&assembly(2.0), &doc);
        assert_eq!(refusal["status"], "error", "{refusal}");
        assert!(refusal["message"].as_str().unwrap().contains("77"), "{refusal}");
    }
}
