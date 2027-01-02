use super::*;
use parcad_core::selectors::{Axis, AxisRef, EdgeExtrema, EdgeQuery};

mod part1;
mod part2;
mod part3;
mod phase1;
mod phase2;
mod phase3;
mod phase4a;
mod phase4b;
mod scrape;
mod seams;
mod smooth;

fn polygon_wire(points: &[[f64; 2]]) -> Wire {
    let edges: Vec<Edge> = points
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let b = points[(i + 1) % points.len()];
            Edge::segment(DVec3::new(a[0], a[1], 0.0), DVec3::new(b[0], b[1], 0.0))
        })
        .collect();
    Wire::from_edges(&edges)
}

fn cube_at(x: f64) -> Doc {
    serde_json::from_str(&format!(
        r#"{{"units":"mm","root":1,"nodes":[{{"op":"cuboid","size":{{"x":10,"y":10,"z":10}}}},{{"op":"translate","child":0,"by":{{"x":{x},"y":0,"z":0}}}}]}}"#
    ))
    .unwrap()
}

fn cube_offset(x: f64, y: f64, z: f64) -> Doc {
    serde_json::from_str(&format!(
        r#"{{"units":"mm","root":1,"nodes":[{{"op":"cuboid","size":{{"x":10,"y":10,"z":10}}}},{{"op":"translate","child":0,"by":{{"x":{x},"y":{y},"z":{z}}}}}]}}"#
    ))
    .unwrap()
}

/// Whether the cache served `doc`'s root from the build of `built_in`:
/// a hit keeps the ids that build recorded, a build replaces them.
fn served_from(cache: &BuildCache, doc: &Doc, built_in: &Doc) -> bool {
    let key = (doc.subtree_key(doc.root, &mut vec![None; doc.nodes.len()]).unwrap(), offset_key(DVec3::ZERO));
    cache.entries.get(&key).is_some_and(|entry| entry.ids == subtree_ids(built_in, built_in.root).unwrap())
}

/// Two cubes 3 mm apart as named bodies, the second tagged `far`, and a
/// treatment on the first selecting by that tag when `treated` is set.
fn two_body_doc(treated: bool) -> Doc {
    let mut nodes = vec![
        serde_json::json!({"op":"cuboid","size":{"x":10,"y":10,"z":10}}),
        serde_json::json!({"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"far"}),
        serde_json::json!({"op":"translate","child":1,"by":{"x":13,"y":0,"z":0}}),
    ];
    let near = if treated {
        nodes.push(serde_json::json!({
            "op":"fillet","child":0,"radius":1,
            "selector":{"on":"far","dihedral":"convex"}
        }));
        3
    } else {
        0
    };
    nodes.push(serde_json::json!({"op":"bodies","bodies":[
        {"name":"near","child":near},{"name":"far","child":2}
    ]}));
    serde_json::from_value(serde_json::json!({
        "units":"mm","root":nodes.len()-1,"nodes":nodes
    }))
    .unwrap()
}

/// How many edges of the welded mesh do not join two triangles, as
/// `serve::draw` counts them to refuse a solid. On a copy with no mesh: the
/// checks before this leave a fine one, which a coarser request would reuse.
fn open_mesh_edges(shape: &Shape, deflection: f64) -> usize {
    let settings = opencascade::mesh::MeshSettings { deflection, ..Default::default() };
    let mesh = shape.bare_copy().unwrap().mesh_with(&settings).expect("the solid meshes");
    let welded = parcad_core::mesh::Tessellation {
        vertices: mesh.vertices.iter().map(|v| v.as_vec3().to_array()).collect(),
        triangles: mesh.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        resolution_mm: deflection,
    }
    .welded();
    welded.stats().non_manifold_edges
}

fn refusal_of(graph: &str) -> String {
    let doc: Doc = serde_json::from_str(graph).unwrap();
    match build_part(&doc) {
        Ok(_) => panic!("built a part the kernel's own checks should refuse: {graph}"),
        Err(e) => format!("{e:#}"),
    }
}

/// What kind of surface each face of a one-solid part is, beside the
/// chains of nodes that made it.
fn made_by(part: &BuiltPart) -> Vec<(String, Vec<Vec<u32>>)> {
    let faces = crate::perceive::describe_faces(&part.shape);
    assert_eq!(faces.len(), part.names[0].made_by.len(), "one record per face");
    faces.into_iter().map(|face| face.surface.kind).zip(part.names[0].made_by.iter().cloned()).collect()
}

fn graph(json: serde_json::Value) -> Doc {
    serde_json::from_value(json).unwrap()
}

fn empty_doc() -> Doc {
    graph(serde_json::json!({"units":"mm","root":0,"nodes":[]}))
}

/// A 40 × 40 × 10 plate (node 0) less a cylinder (1) moved 5 mm along x (2).
fn drilled_plate() -> Doc {
    graph(serde_json::json!({"units":"mm","root":3,"nodes":[
        {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
        {"op":"cylinder","r":3,"h":20},
        {"op":"translate","child":1,"by":{"x":5,"y":0,"z":0}},
        {"op":"difference","base":0,"tools":[2],"blend":0}
    ]}))
}

/// Two 10 × 10 × 3 pieces 10 mm apart (node 4) less `tool`, a box at
/// `at` intersected with a longer one: a compound, as every intersection is.
fn two_pieces_less_a_compound(tool: [f64; 3], at: [f64; 3]) -> Doc {
    let [x, y, z] = tool;
    graph(serde_json::json!({"units":"mm","root":10,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":3}},
        {"op":"translate","child":0,"by":{"x":-10,"y":0,"z":1.5}},
        {"op":"cuboid","size":{"x":10,"y":10,"z":3}},
        {"op":"translate","child":2,"by":{"x":10,"y":0,"z":1.5}},
        {"op":"union","children":[1,3],"blend":0},
        {"op":"cuboid","size":{"x":x,"y":y,"z":z}},
        {"op":"translate","child":5,"by":{"x":at[0],"y":at[1],"z":at[2]}},
        {"op":"cuboid","size":{"x":x,"y":2.0 * y,"z":z}},
        {"op":"translate","child":7,"by":{"x":at[0],"y":at[1],"z":at[2]}},
        {"op":"intersection","children":[6,8],"blend":0},
        {"op":"difference","base":4,"tools":[9],"blend":0}
    ]}))
}
