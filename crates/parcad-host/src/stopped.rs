//! What a build the kernel stopped is counted under in a hosted server's totals: words from closed sets, read from the
//! kernel's own refusals, never a script's text, a part's name or a body's (docs/HOSTING.md, "Daily totals").

use crate::mcp::error_data;
use parcad_core::graph::Doc;
use parcad_occt::backstop::Backstop;

fn op_named(doc: &Doc, read: &serde_json::Value) -> Option<String> {
    read["node"].as_u64().and_then(|node| doc.op_name(node as usize).ok()).filter(|op| !op.is_empty())
}

/// What a build stopped at the time limit was on, for the totals: the phase
/// its stage opens with, else the op of the node the stage names. Never the
/// stage itself, which can carry a body's name or a node's label.
pub(crate) fn stopped_at(doc: &Doc, timeout: &str) -> String {
    let stage = timeout.split_once("was still ").map_or("", |(_, rest)| rest);
    if let Some(phase) = phase_of(stage) {
        return phase.to_string();
    }
    op_named(doc, &error_data(stage)).unwrap_or_else(|| "other".to_string())
}

/// Strip any leading `body \`name\`: ` prefix, which the author chose.
fn strip_body(text: &str) -> &str {
    text.strip_prefix("body `").and_then(|rest| rest.split_once("`: ")).map_or(text, |(_, rest)| rest)
}

/// The phase of the kernel's work a stage it reports opens, from a closed set.
pub(crate) fn phase_of(stage: &str) -> Option<&'static str> {
    let stage = strip_body(stage);
    let phases: [(&'static str, &[&str]); 7] = [
        ("building", &["starting up", "reading the request", "reading a STEP file", "lowering the graph", "building the part", "building the reference"]),
        ("meshing", &["tessellating", "comparing the mesh", "finding the operation"]),
        ("exporting", &["writing STL", "writing STEP"]),
        ("overhang", &["measuring overhang"]),
        ("finish", &["reading the edge finish"]),
        ("motion", &["moving a body", "moving the bodies", "driving the mechanism"]),
        (
            "measuring",
            &[
                "measuring",
                "naming",
                "describing",
                "counting",
                "integrating",
                "locating",
                "checking which way",
                "checking the fit",
                "bounding body",
                "finding what stands",
                "intersecting the two",
                "reading a press fit",
                "lifting",
                "pulling",
                "done",
                "encoding the reply",
            ],
        ),
    ];
    phases.iter().find(|(_, opens)| opens.iter().any(|open| stage.starts_with(open))).map(|(phase, _)| *phase)
}

/// What a refusal is counted under: the backstop behind meshing that wrote it, with the op that made it where it
/// names one; else the op of the node it names; else the phase the kernel was in. Every word is from a closed set,
/// whatever a body is called.
pub(crate) fn refused_under(doc: &Doc, refusal: &str) -> String {
    let stripped = strip_body(refusal);
    let read = error_data(stripped);
    let op = || op_named(doc, &read);
    let phase = read["stage"].as_str().and_then(phase_of).unwrap_or("other");
    let backstop = Backstop::named_in(stripped).filter(|_| matches!(phase, "meshing" | "measuring"));
    match backstop.map(Backstop::word) {
        Some(word) => op().map_or_else(|| format!("no_node_{word}"), |op| format!("{word}_{op}")),
        None => op().unwrap_or_else(|| format!("no_node_{phase}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{script, service};
    use parcad_occt::backstop;

    /// Two builds stopped at a hosted server's limit, and nothing said what
    /// they were on. The totals now do, in words from closed sets: a label or
    /// a body's name that reads like a phase or a node changes nothing.
    #[test]
    fn a_timeout_is_counted_under_what_the_kernel_was_on() {
        let built = script::build("return box(10, 10, 10).fillet(1, '|Z');").unwrap();
        let doc = service::parse_graph(built.graph).unwrap();
        let fillet = (0..doc.nodes.len()).find(|&node| doc.op_name(node).unwrap() == "fillet").expect("a fillet node");
        let stopped = |stage: &str| {
            let refusal = format!(
                "the geometry kernel was still {stage} after 60s and was stopped: 60s is the most this server gives one build"
            );
            assert_eq!(error_data(&refusal)["kind"], "timeout");
            stopped_at(&doc, &refusal)
        };
        assert_eq!(stopped(&format!("fillet node {fillet} (measuring overhang)")), "fillet");
        assert_eq!(stopped("lowering the graph"), "building");
        assert_eq!(stopped(&format!("body `node {fillet}`: measuring overhang as it prints")), "overhang");
        assert_eq!(stopped("body `tessellating`: reading the edge finish"), "finish");
        assert_eq!(stopped("tessellating"), "meshing");
        assert_eq!(stopped("tessellating from nothing at 0.005 mm (the mesh did not close)"), "meshing");
        assert_eq!(stopped("finding the operation that made it"), "meshing");
        assert_eq!(stopped("a step added later"), "other");
    }

    /// It ends in a timeout's words, and a model told "timeout" asks for more time.
    #[test]
    fn memory_run_out_is_no_timeout() {
        let refusal = parcad_occt::OcctError::OutOfMemory { stage: "union node 3 (line 13)".into(), cap_mb: 2304 }.to_string();
        assert_eq!((&error_data(&refusal)["kind"], &error_data(&refusal)["node"]), (&"out_of_memory".into(), &3.into()), "{refusal}");
    }

    /// Eight builds of one day were counted under "other", which names nothing to look at. Read from the kernel's
    /// source, so a stage added there without a node or a phase fails here.
    #[test]
    fn every_stage_the_kernel_prints_has_a_word_to_be_counted_under() {
        fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../parcad-occt/src"), &mut files);
        let mut read = 0;
        let mut unnamed = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for (at, _) in source.match_indices("breadcrumb(") {
                if source[..at].ends_with("fn ") || source[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let call = source[at + "breadcrumb(".len()..].trim_start().trim_start_matches("&format!(").trim_start();
                let Some(stage) = call.strip_prefix('"').and_then(|rest| rest.split('"').next()) else {
                    unnamed.push(format!("{}: a stage that is no literal: {}", file.display(), call.lines().next().unwrap_or("")));
                    continue;
                };
                read += 1;
                // `probe_below` is handed its `stage`, which reads "fillet at node 4".
                let names_a_node = stage.contains("node {") || stage.starts_with("{stage}: ");
                if !names_a_node && phase_of(stage.trim_start_matches("{who}")).is_none() {
                    unnamed.push(format!("{}: {stage}", file.display()));
                }
            }
        }
        assert!(read > 80, "only {read} stages found: the search no longer reads the kernel's source");
        assert!(
            unnamed.is_empty(),
            "a build stopped here is counted under \"other\". Name the node, open the stage with a phase of `phase_of`, \
             or say it with `note` if it tells what was found:\n{}",
            unnamed.join("\n")
        );
    }

    #[test]
    fn a_refusal_that_names_no_node_is_counted_under_the_phase_it_stopped_in() {
        let doc = service::parse_graph(script::build("return box(10, 10, 10);").unwrap().graph).unwrap();
        let under = |message: &str| refused_under(&doc, message);
        assert_eq!(under("the part has a surface body, and STL describes closed solids (while writing STL)"), "no_node_exporting");
        assert_eq!(under("cannot place it (while body `lid`: measuring overhang)"), "no_node_overhang");
        assert_eq!(under("something odd (while juggling)"), "no_node_other");
    }

    /// Read back from the kernel's own sentences: a backstop reworded there counts under its word here. A body named
    /// like a phase moves nothing out of the closed set, and nothing of its name into it.
    #[test]
    fn a_refused_mesh_is_counted_under_the_backstop_that_refused_it() {
        let doc = service::parse_graph(script::build("return box(10, 10, 10);").unwrap().graph).unwrap();
        let under = |message: String, stage: &str| refused_under(&doc, &format!("{message} (while {stage})"));
        let line = [[[1.0, 0.0, 0.0], [1.0, 0.0, 8.0]]];
        for who in ["", "body `lid`: ", "body `writing STL`: ", "body `built a broken solid`: ", "body `node 0`: "] {
            let refused = [
                (backstop::open(who, 4, 96), "no_node_mesh_open"),
                (backstop::broken(who, "face 18: BRepCheck_UnorientableShape", 42), "no_node_solid_broken"),
                (backstop::touching(who, &line), "no_node_mesh_touching"),
                (backstop::cracked(who, 20.0, 25.0), "no_node_mesh_cracked"),
                (backstop::inside_out(who, 1, 1, -1000.0, false), "no_node_mesh_inside_out"),
                (backstop::faces_missing(who, 6, 5), "no_node_mesh_faces_missing"),
                (backstop::volume_off(who, 4188.8, 727.7, 25.1, 0.01), "no_node_mesh_volume_off"),
            ];
            for (message, word) in refused {
                assert_eq!(under(message, "tessellating"), word);
            }
            assert_eq!(under(format!("{who}BRepMesh reported the mesh not done"), "tessellating"), "no_node_meshing");
        }
        let filleted = service::parse_graph(script::build("return box(10, 10, 10).fillet(1, '|Z');").unwrap().graph).unwrap();
        let fillet = (0..filleted.nodes.len()).find(|&node| filleted.op_name(node).unwrap() == "fillet").expect("a fillet node");
        let broken = backstop::made_at(&backstop::broken("", "face 18: BRepCheck_UnorientableShape", 42), fillet, "sphere");
        assert_eq!(refused_under(&filleted, &format!("{broken} (while tessellating)")), "solid_broken_fillet");
    }
}
