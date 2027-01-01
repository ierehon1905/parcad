//! What a sweep's reply says of its variants' verdicts, in lines short enough
//! for thirty-two of them.

use super::{named_or_counted, Judged, Row};
use parcad_evaluation::Verdicts;
use serde_json::{json, Map, Value};

/// Sizes of opening a sweep names before it counts the rest.
const OPENINGS_LISTED: usize = 8;

/// Each size of hole or pocket no check reads, once, and the variants it is in.
pub(super) fn openings(rows: &[Row]) -> Vec<String> {
    let judged: Vec<(&str, &Judged)> = rows.iter().filter_map(|row| Some((row.name.as_str(), row.judged()?.as_ref()))).collect();
    let mut sizes: Vec<(&String, Vec<&str>)> = Vec::new();
    for (name, judged) in &judged {
        for size in judged.door.verdicts.openings.iter().flat_map(|openings| &openings.unchecked) {
            match sizes.iter_mut().find(|(known, _)| *known == size) {
                Some((_, names)) => names.push(name),
                None => sizes.push((size, vec![name])),
            }
        }
    }
    let whose = |names: &[&str]| if names.len() == judged.len() { "every variant".to_string() } else { named_or_counted(names) };
    let mut lines: Vec<String> = sizes.iter().take(OPENINGS_LISTED).map(|(size, names)| format!("{size}: {}", whose(names))).collect();
    if sizes.len() > OPENINGS_LISTED {
        let left = sizes.len() - OPENINGS_LISTED;
        lines.push(format!("and {left} more sizes: evaluate_part with `variant` naming one lists its own"));
    }
    lines
}

pub(super) fn verdict_lines(verdicts: &Verdicts, out: &mut Map<String, Value>) {
    if let Some(checks) = &verdicts.checks {
        let failed = checks.failed.len();
        out.insert("checks".into(), json!(if failed == 0 { format!("{} passed", checks.passed) } else { format!("{failed} failed, {} passed", checks.passed) }));
        if let Some(so_far) = &checks.so_far {
            out.insert("so_far".into(), json!(so_far));
        }
    }
    let checks = verdicts.checks.iter().flat_map(|checks| checks.failed.iter().map(|failed| failed.sentence()));
    let print = verdicts.print_check.iter().flat_map(|print| print.failed.iter().map(|failed| failed.what.clone()));
    let failing: Vec<String> = checks.chain(print).collect();
    if !failing.is_empty() {
        out.insert("failing".into(), json!(failing));
    }
    if let Some(brief) = verdicts.brief.as_ref().filter(|brief| brief.failing()) {
        out.insert("brief".into(), json!(brief.verdict));
    }
    if let Some(print) = &verdicts.print_check {
        let count = print.flagged.len() + print.unlisted;
        out.insert("print_check".into(), json!(if print.verdict == "flagged" { format!("flagged, {count} {}", if count == 1 { "place" } else { "places" }) } else { print.verdict.to_string() }));
    }
}
