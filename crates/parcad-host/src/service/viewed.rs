//! The part as a chat's viewer is sent it: light enough for one reply, and
//! with its checks where they are judged soon.

use super::*;
use std::sync::Arc;

/// [`evaluate_to_view`] on a mesh a chat's reply can carry, however heavy the
/// part. Kept beside the build it is of, whose own mesh every other caller wants.
pub fn evaluate_at_a_glance(doc: &Doc, budget: Duration) -> Result<Evaluated, String> {
    let graph = serde_json::to_string(doc).map_err(|e| format!("encoding the graph: {e}"))?;
    let key = crate::tenant::key(&graph);
    if let Some(kept) = builds::cached_glance(&key) {
        crate::limits::build_reused();
        return parcad_evaluation::evaluated(doc, &kept, 0, true);
    }
    let opts = parcad_occt::Options {
        timeout: budget,
        mesh_for: MeshFor::Glance,
        drawing: true,
        pairs: parcad_occt::Pairs::Held,
        ..pair_options(doc)
    };
    let from = std::time::Instant::now();
    let success = Arc::new(kernel(|| parcad_occt::evaluate(doc, &opts).map_err(said))?);
    builds::keep_glance(&key, &success);
    parcad_evaluation::evaluated(doc, &success, from.elapsed().as_millis() as u64, false)
}

/// A mesh of more triangles is not what a photo is set up from: the part is photographed at a glance (`photo_scene.rs`).
pub(crate) const PHOTO_MAX_TRIANGLES: usize = 400_000;

/// Keep the light mesh a photo of this part needs with its build, while a
/// worker still holds the part: later, only building all of it again makes one.
/// For a hosted server, whose window traces its photos itself. A part it
/// cannot draw so is refused when a photo asks.
pub(super) fn light_for_a_photo(doc: &Doc, built: &builds::Built, over_triangles: usize, budget: Duration) {
    if hosted() && built.success.indices.len() / 3 > over_triangles {
        let _ = evaluate_at_a_glance(doc, budget);
    }
}

/// How long the chat viewer's part waits for its checks once it can be drawn:
/// long enough for a hinge, and a 66-body part with 158 motion pairs, minutes of them, is on screen without.
const CHECKS_WHILE_WAITING: Duration = Duration::from_secs(2);

/// [`evaluate_to_view`] for the chat viewer, which also marks its sliders where
/// a motion check fails: with the checks if they are judged by
/// [`CHECKS_WHILE_WAITING`], and without them if they are not. What was measured
/// of them stays with the build, so the next caller goes on from there.
pub fn evaluate_to_play(doc: &Doc, budget: Duration) -> Result<Evaluated, String> {
    let drawn = evaluate_to_view(doc, budget)?;
    if drawn.snapshot.verdicts.checks.is_some() || !doc.checks.iter().any(|check| check.moves_a_body()) {
        return Ok(drawn);
    }
    // A slider needs the axis, and one the script left to the kernel comes back with the swept checks.
    if doc.checks.iter().any(|check| check.motion().is_some_and(|motion| motion.frame().is_some())) {
        return evaluate_naming(doc, Some(budget), &[], MeshFor::Overview);
    }
    // The part is drawn: whatever stops its checks here is told by the call that asks for them.
    Ok(checked_soon(doc, budget, CHECKS_WHILE_WAITING).ok().flatten().unwrap_or(drawn))
}

/// The part with its checks, if they are all judged `within` that; `None` when time runs out first.
fn checked_soon(doc: &Doc, budget: Duration, within: Duration) -> Result<Option<Evaluated>, String> {
    let from = std::time::Instant::now();
    let left = || within.saturating_sub(from.elapsed());
    let mut built = build_exact(doc, Some(budget), false, Needs::Drawing, MeshFor::Overview)?;
    let opts = parcad_occt::Options { timeout: budget, mesh_for: MeshFor::Overview, ..pair_options(doc) };
    if built.success.drawing {
        built = finished(doc, built, parcad_occt::Pairs::Held, &opts)?;
    }
    if built.success.pairs_left > 0 {
        built = more_pairs(doc, built, Some(left()), &opts)?;
    }
    if built.success.pairs_left > 0 || left().is_zero() {
        return Ok(None);
    }
    let mut evaluated = parcad_evaluation::evaluated(doc, &built.success, built.wall_ms, built.reused)?;
    let time = MotionTime { timeout: budget, soft: left(), hard: left() };
    if !matches!(judged_checks(doc, &built, &evaluated.snapshot, Some(budget), time)?, Some(ChecksNow::Judged(_))) {
        return Ok(None);
    }
    evaluated.measuring = with_known_verdicts(doc, &built, &mut evaluated.snapshot, None);
    Ok(Some(evaluated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::tests::own_build_cache;

    /// What a photo of a heavy part is set up from is kept while a worker holds
    /// the part, on a server; a machine with a disk of its own makes none.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_heavy_part_is_light_for_a_photo_before_one_is_asked_for() {
        let tenants = crate::tenant::tests::fresh_root("tenants");
        let account = crate::tenant::tests::hosted_at("light-for-a-photo", &tenants);
        let _cache = own_build_cache(&[&account]);
        let part: Doc = serde_json::from_value(serde_json::json!({
            "units": "mm", "root": 0, "nodes": [{ "op": "cylinder", "r": 4.0, "h": 9.0 }]
        }))
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let ask = crate::limits::Ask { tool: "evaluate_part", arguments: b"{}", kind: crate::limits::Kind::Build, exports: false, loops: true };
        let call = runtime.block_on(crate::limits::admit(&account, &ask)).unwrap();
        crate::tenant::scope(account, || {
            crate::limits::enter(Some(call), || {
                let within = Duration::from_secs(20);
                let built = build_exact(&part, Some(within), false, Needs::Drawing, MeshFor::Showing).unwrap();
                let triangles = built.success.indices.len() / 3;
                light_for_a_photo(&part, &built, triangles, within);
                assert!(builds::cached_glance(&built.key).is_none(), "light enough as it is");
                light_for_a_photo(&part, &built, triangles - 1, within);
                assert!(builds::cached_glance(&built.key).is_some());
            })
        });
        let here = crate::tenant::tests::local_at(&tenants);
        let _own = own_build_cache(&[&here]);
        crate::tenant::scope(here, || {
            let built = build_exact(&part, None, false, Needs::Drawing, MeshFor::Showing).unwrap();
            light_for_a_photo(&part, &built, 0, Duration::from_secs(20));
            assert!(builds::cached_glance(&built.key).is_none());
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }
}
