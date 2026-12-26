//! The one test that builds every example and every corpus part, on its own because it takes minutes.

use super::*;

/// Every evaluate_part reply fits its budget, whatever the part: each
/// seeded example, each corpus part in named bodies — the pantry rack's
/// 31 bodies sent 88,214 characters before the budget — and 60 bodies
/// generated here, 1,770 pairs, which sent 285,175.
#[test]
#[ignore = "needs the kernel worker"]
fn fits_its_budget_whatever_the_part() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut parts: Vec<(String, String)> = Vec::new();
    for dir in ["examples", "examples/field-instrument", "examples/fusion360", "eval/scripts"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "js") {
                continue;
            }
            let script = std::fs::read_to_string(&path).unwrap();
            if dir != "eval/scripts" || script.contains("return {") || script.contains(".reference()") {
                parts.push((path.display().to_string(), script));
            }
        }
    }
    let generated = "const bodies = {};\n\
        for (let i = 0; i < 60; i++) {\n\
          const cube = box(10, 10, 10).fillet(1, \">Z\").tag(`cube${i}`).at((i % 10) * 12, Math.floor(i / 10) * 12, 5);\n\
          bodies[`cube${i}`] = i % 3 === 2 ? cube.reference() : cube;\n\
        }\n\
        return bodies;";
    parts.push(("60 generated bodies".to_string(), generated.to_string()));
    // hosted.yml deals the parts over several machines; sorted, so that every machine deals them alike.
    parts.sort();
    let (share, shares) = std::env::var("PARCAD_REPLY_SHARE").map_or((1, 1), |of| {
        let (share, shares) = of.split_once('/').expect("PARCAD_REPLY_SHARE as K/N");
        (share.parse::<usize>().unwrap(), shares.parse::<usize>().unwrap())
    });
    assert!((1..=shares).contains(&share), "no share {share} of {shares}");
    let parts: Vec<_> = parts.into_iter().skip(share - 1).step_by(shares).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let build_the_rest = || {
        let mut built = Vec::new();
        while let Some((name, script)) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let request: Args<EvaluateRequest> = serde_json::from_value(serde_json::json!({ "script": script, "timeout_s": 120 })).unwrap();
            // A refusal case, or a part that imports another, is not a reply.
            let Ok(reply) = run(Parcad::new().evaluate_part(Parameters(request))) else { continue };
            let text = &reply.content[0].as_text().expect("the measurements as text").text;
            let chars = text.chars().count();
            assert!(chars <= reply_budget::REPLY_BUDGET_CHARS, "{name} replied with {chars} characters");
            built.push((name.as_str(), reply.structured_content.unwrap()));
        }
        built
    };
    let built: Vec<_> = std::thread::scope(|scope| {
        let lanes: Vec<_> = (0..4).map(|_| scope.spawn(build_the_rest)).collect();
        lanes.into_iter().flat_map(|lane| lane.join().expect("every part in the lane fits")).collect()
    });
    assert!(built.len() > 40 / shares, "only {} parts built: is the worker the one these sources expect?", built.len());
    for many in ["pantry-rack.js", "60 generated bodies"] {
        if !parts.iter().any(|(name, _)| name.ends_with(many)) {
            continue; // another share's
        }
        let (_, reply) = built.iter().find(|(name, _)| name.ends_with(many)).unwrap_or_else(|| panic!("{many} did not build"));
        let unlisted = &reply["between_bodies_unlisted"];
        assert!(unlisted["unlisted"].as_u64().unwrap() > 400, "{many}: {unlisted}");
        assert!(unlisted["ask"].as_str().unwrap().starts_with("evaluate_part with bodies: ["), "{many}: {unlisted}");
    }
    if let Some((_, rack)) = built.iter().find(|(name, _)| name.ends_with("pantry-rack.js")) {
        let first = &rack["between_bodies"][0];
        assert_eq!((first["a"].as_str(), first["b"].as_str(), first["verdict"].as_str()), (Some("shelf4"), Some("jar3e"), Some("interfering")), "the one jar drawn into a shelf leads the pairs");
    }
}
