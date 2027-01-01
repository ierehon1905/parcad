//! The files a shared part's page offers to download.

use crate::service::{self, Evaluated};
use parcad_core::graph::Doc;
use std::time::Duration;

/// Each file by name, and the formats the page lists.
pub(super) fn of(doc: &Doc, evaluated: &Evaluated, kernel: Duration, title: &str) -> Result<(Vec<(String, Vec<u8>)>, Vec<String>), String> {
    let mut files = Vec::new();
    let mut formats = Vec::new();
    // A surface has no inside to print, and only STEP carries it.
    let bodies = &evaluated.snapshot.named_bodies;
    let printable = if bodies.is_empty() {
        evaluated.snapshot.kind == "solid"
    } else {
        bodies.iter().filter(|body| !evaluated.reference_bodies.contains(&body.name)).all(|body| body.kind == "solid")
    };
    if printable {
        files.push(("part.3mf".to_string(), service::export_3mf(doc, Some(kernel), title, None)?.bytes));
        files.push(("part.stl".to_string(), service::export_stl(doc, Some(kernel))?.bytes));
        formats.extend(["3mf".to_string(), "stl".to_string()]);
    }
    let named = parcad_occt::StepTitle { part: title.to_string(), ..Default::default() };
    match service::export_step(doc, Some(kernel), &named) {
        Ok(step) => {
            files.push(("part.step".to_string(), step.bytes));
            formats.push("step".to_string());
        }
        // The page still has the whole part as 3MF and STL.
        Err(e) if printable && e.contains(parcad_occt::STEP_LEFT_FACES_OUT) => {}
        Err(e) => return Err(e),
    }
    Ok((files, formats))
}
