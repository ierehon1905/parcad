//! What a save reads of a script before it writes one: save_project's build,
//! judged as the part opens and in every variant it declares.

use crate::{mcp::located, service, variants};
use parcad_core::graph::Doc;

/// A script about to be saved as project `name`, with `files` of it in place of the saved ones.
pub(crate) fn source(script: &str, name: &str, files: std::collections::BTreeMap<String, String>) -> service::Resolved {
    service::Resolved {
        script: script.to_string(),
        project: Some(name.to_string()),
        before: String::new(),
        edits_applied: 0,
        matched_loosely: Vec::new(),
        file: "part.js".to_string(),
        files,
        variant: None,
    }
}

pub(crate) struct Judged {
    /// The door of the part as it opens, or why it does not build.
    pub built: Result<service::Door, String>,
    /// Every variant the part declares.
    pub swept: Option<variants::Sweep>,
    /// The graph of the part as it opens, of a script that gives one.
    pub opens: Option<Doc>,
}

pub(crate) fn judged(source: &service::Resolved, timeout_s: Option<f64>) -> Result<Judged, String> {
    let broken = |e: String, opens: Option<Doc>| Judged { built: Err(e), swept: None, opens };
    let budget = service::budget(timeout_s);
    let built = match source.build(budget.script) {
        Ok(built) => built,
        Err(e) => return Ok(broken(e, None)),
    };
    let within = variants::Within::of(timeout_s, built.variants.as_ref().map_or(1, |declared| declared.variants.len()));
    let doc = match service::parse_graph(built.graph.clone()) {
        Ok(doc) => doc,
        Err(e) => return Ok(broken(e, None)),
    };
    let mut opens = service::evaluate(&doc, timeout_s.map(|_| budget.kernel)).map_err(|e| located(&built, &doc, e));
    if let Ok(evaluated) = &mut opens {
        service::read_sized_holes(evaluated, &doc, &built.holes);
    }
    let Some(declared) = built.variants.clone() else {
        return Ok(Judged { built: opens.map(|evaluated| service::Door::of(&evaluated)), swept: None, opens: Some(doc) });
    };
    let door = match opens {
        Ok(evaluated) => {
            variants::remember(&doc, &built.holes, &evaluated);
            Ok(service::Door::of(&evaluated))
        }
        // A part that does not build as it opens is saved as the broken file it is; one out of time is not known to be.
        Err(e) if crate::mcp::error_data(&e)["kind"] != "timeout" => return Ok(broken(e, Some(doc))),
        Err(e) => Err(e),
    };
    let swept = variants::sweep(source, declared, &variants::Which::Every, within)?;
    Ok(Judged { built: door, swept: Some(swept), opens: Some(doc) })
}
