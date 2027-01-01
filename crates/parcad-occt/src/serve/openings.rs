//! A part's holes and pockets read body by body, side by side, and kept: a
//! body's openings depend on its own shape and tags alone. How loosely one
//! body stands in another's hole is read after them, each pair on copies of
//! its own: `openings/standing.rs`.

use super::{MeasureCache, Measured};
use crate::openings::{openings, with_what_stands_in, Opened, PairsHeld};
use crate::perceive;
use crate::protocol::{breadcrumb, BodyKind, FaceSummary, LoosestGap, OpeningMeasure};
use crate::threads::side_by_side;
use parcad_core::graph::Doc;

/// A body's openings, its faces numbered from its own first, and the tags they were read with.
pub(super) struct KeptOpenings {
    face_tags: Vec<Vec<String>>,
    found: Vec<OpeningMeasure>,
}

/// Every opening of the part's own solid bodies with what stands in each, and
/// the widest gap round each body a check holds in a hole of another.
pub(super) fn openings_of(
    doc: &Doc,
    bodies: &[perceive::Body],
    keys: &[Option<String>],
    measured: &[(bool, Measured)],
    face_offsets: &[usize],
    measures: &mut MeasureCache,
    one_at_a_time: bool,
) -> (Vec<OpeningMeasure>, Vec<LoosestGap>) {
    let held = PairsHeld::of(doc);
    let mut read: Vec<Option<Vec<OpeningMeasure>>> = Vec::new();
    let mut unread: Vec<usize> = Vec::new();
    for (at, ((body, key), (reference, measured))) in bodies.iter().zip(keys).zip(measured).enumerate() {
        // A reference is read for what a check holds against it, a bought body for a `holes` check.
        let is_read = measured.kind == BodyKind::Solid && (!reference || body.name.is_some_and(|name| held.names(name)));
        let kept = is_read.then(|| measures.kept(body, key)).flatten().and_then(|kept| kept.openings.as_ref());
        let kept = kept.filter(|kept| kept.face_tags == body.face_tags).map(|kept| kept.found.clone());
        if is_read && kept.is_none() {
            unread.push(at);
        }
        read.push(kept);
    }

    struct Read<'a> {
        bodies: &'a [perceive::Body<'a>],
        measured: &'a [(bool, Measured)],
    }
    // A finished shape is only read here: docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn faces(&self, at: usize) -> &[FaceSummary] {
            &self.measured[at].1.faces
        }

        fn openings(&self, at: usize) -> Vec<OpeningMeasure> {
            let body = &self.bodies[at];
            let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
            breadcrumb(&format!("{who}measuring its openings"));
            openings(body, self.faces(at))
        }
    }
    let work = Read { bodies, measured };
    // The last is taken first.
    unread.sort_by_key(|&at| work.faces(at).len());
    let found = if one_at_a_time {
        unread.into_iter().map(|at| (at, work.openings(at))).collect()
    } else {
        side_by_side(unread, |at| (at, work.openings(at)))
    };
    for (at, found) in found {
        if let Some(kept) = measures.kept(&bodies[at], &keys[at]) {
            kept.openings = Some(KeptOpenings { face_tags: bodies[at].face_tags.clone(), found: found.clone() });
        }
        read[at] = Some(found);
        #[cfg(test)]
        {
            measures.opened += 1;
        }
    }

    let opened: Vec<Opened> = bodies
        .iter()
        .zip(read)
        .zip(measured)
        .zip(face_offsets)
        .map(|(((body, openings), (reference, _)), &first_face)| Opened { body, reference: *reference, first_face, openings })
        .collect();
    with_what_stands_in(opened, doc, &held, one_at_a_time)
}

#[cfg(test)]
mod tests {
    use crate::backend::BuildCache;
    use crate::protocol::Request;
    use serde_json::{json, Value};

    /// A plate with a D-bore and a counterbored hole, a hub and a clevis, with what stands in each.
    fn fitted_doc(plate_thick: f64) -> Value {
        json!({ "units": "mm", "root": 21, "nodes": [
            {"op": "cuboid", "size": {"x": 60, "y": 30, "z": plate_thick}},
            {"op": "cylinder", "r": 3.1, "h": 40},
            {"op": "cuboid", "size": {"x": 10, "y": 5.6, "z": 40}},
            {"op": "translate", "child": 2, "by": {"x": 0, "y": -0.3, "z": 0}},
            {"op": "intersection", "children": [1, 3], "blend": 0},
            {"op": "translate", "child": 4, "by": {"x": -15, "y": 0, "z": 0}},
            {"op": "cylinder", "r": 4, "h": 40},
            {"op": "translate", "child": 6, "by": {"x": 15, "y": 0, "z": 0}},
            {"op": "difference", "base": 0, "tools": [5, 7], "blend": 0},
            {"op": "cylinder", "r": 3, "h": 30},
            {"op": "translate", "child": 9, "by": {"x": -15, "y": 0, "z": 0}},
            {"op": "cuboid", "size": {"x": 10, "y": 5.4, "z": 40}},
            {"op": "translate", "child": 11, "by": {"x": -15, "y": -0.3, "z": 0}},
            {"op": "intersection", "children": [10, 12], "blend": 0},
            {"op": "cylinder", "r": 3.5, "h": 30},
            {"op": "translate", "child": 14, "by": {"x": 15, "y": 0, "z": 0}},
            {"op": "cuboid", "size": {"x": 12, "y": 12, "z": 6}},
            {"op": "cylinder", "r": 3.9, "h": 20},
            {"op": "difference", "base": 16, "tools": [17], "blend": 0},
            {"op": "translate", "child": 18, "by": {"x": 15, "y": 0, "z": 12}},
            {"op": "cuboid", "size": {"x": 4, "y": 4, "z": 4}},
            {"op": "bodies", "bodies": [
                {"name": "plate", "child": 8},
                {"name": "jig", "child": 19, "reference": true},
                {"name": "flatted", "child": 13, "group": ["shafts"]},
                {"name": "round", "child": 15, "group": ["shafts"]}
            ]}
        ], "checks": [
            {"clear": ["plate", "shafts"], "atLeast": 0.05, "atMost": 0.6},
            {"clear": ["jig", "round"], "atLeast": 0.05, "atMost": 0.5}
        ]})
    }

    fn reply(doc: &Value, cache: &mut BuildCache, one_at_a_time: bool) -> Value {
        let request: Request = serde_json::from_value(json!({
            "doc": doc, "deflection": 0.05, "step_path": null, "stl_path": null, "one_at_a_time": one_at_a_time,
        }))
        .unwrap();
        let mut reply = serde_json::to_value(super::super::run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// Whatever order the threads end in, and whatever was kept: the same
    /// reply, each opening's walls in the part's numbers, a group held body by body.
    #[test]
    fn openings_read_at_once_are_those_read_one_at_a_time_and_an_unchanged_body_keeps_its_own() {
        let doc = fitted_doc(10.0);
        let sequential = reply(&doc, &mut BuildCache::default(), true);
        let mut cache = BuildCache::default();
        let parallel = reply(&doc, &mut cache, false);
        assert_eq!(serde_json::to_string(&parallel).unwrap(), serde_json::to_string(&sequential).unwrap());

        let gaps: Vec<(&str, &str, f64)> = parallel["loosest"]
            .as_array()
            .unwrap()
            .iter()
            .map(|gap| (gap["hole"].as_str().unwrap(), gap["body"].as_str().unwrap(), (gap["widest"]["mm"].as_f64().unwrap() * 100.0).round() / 100.0))
            .collect();
        assert_eq!(gaps, [("jig", "round", 0.4), ("plate", "flatted", 0.1), ("plate", "round", 0.5)], "{}", parallel["loosest"]);
        let openings = parallel["openings"].as_array().unwrap();
        assert_eq!(openings.iter().map(|o| o["body"].as_str().unwrap()).collect::<Vec<_>>(), ["plate", "plate"], "a reference's are not listed");

        let read = cache.measures.opened;
        assert_eq!(reply(&doc, &mut cache, false), sequential);
        assert_eq!(cache.measures.opened, read, "nothing changed and nothing is read again");
        let edited = fitted_doc(12.0);
        let warm = reply(&edited, &mut cache, false);
        assert_eq!(cache.measures.opened, read + 1, "only the plate changed");
        assert_eq!(warm, reply(&edited, &mut BuildCache::default(), true));
    }
}
