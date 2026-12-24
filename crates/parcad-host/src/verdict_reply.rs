//! The `symmetry` and `joints` verdicts as a tool reply carries them: the
//! sentences, without what only a window reads.

use crate::reply_budget::held_list;
use serde_json::{json, Map, Value};

const UNMIRRORED: usize = 4;
const JOINTS: usize = 6;

pub(crate) fn trim(top: &mut Map<String, Value>) {
    if let Some(symmetry) = top.get_mut("symmetry").and_then(Value::as_object_mut) {
        // What a window lights and words its own line from; the sentence carries all of it.
        for pair in symmetry.get_mut("unmirrored").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
            for window_only in ["faces", "diameters_mm", "alike", "holes"] {
                pair.remove(window_only);
            }
        }
        // As the kernel ranked them, the plane most pairs mirror about first; a pair is a question for the user at any size of part.
        held_list(symmetry, "unmirrored", None, UNMIRRORED, |_| false, |_| (0, 0.0), |unlisted| {
            Map::from_iter([("unlisted".to_string(), json!(unlisted.len()))])
        });
    }
    joints(top);
}

/// The joints that come apart first; past the cap, the verdict still counts them.
fn joints(reply: &mut Map<String, Value>) {
    let Some(joints) = reply.get_mut("joints").and_then(Value::as_object_mut) else { return };
    held_list(joints, "joints", None, JOINTS, |_| false, |joint| ((joint["locks"] != false) as u8, 0.0), |unlisted| {
        Map::from_iter([("unlisted".to_string(), json!(unlisted.len()))])
    });
    // What a window lights; the sentence names both and says whether they lock.
    for joint in joints.get_mut("joints").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        for window_only in ["by", "bodies", "locks", "goes_together"] {
            joint.remove(window_only);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loose_joint_is_listed_before_any_that_locks() {
        let joint = |k: usize, locks: bool| json!({ "bodies": ["a", "b"], "locks": locks, "what": format!("joint {k}") });
        let mut all: Vec<Value> = (0..8).map(|k| joint(k, true)).collect();
        all.push(joint(8, false));
        let mut reply = json!({ "joints": { "verdict": "flagged: 1 of 9 joints do not lock", "joints": all } });
        trim(reply.as_object_mut().unwrap());
        let listed = reply["joints"]["joints"].as_array().unwrap();
        assert_eq!((listed.len(), &listed[0]), (JOINTS, &json!({ "what": "joint 8" })));
        assert_eq!(reply["joints"]["joints_unlisted"]["unlisted"], 3);
    }
}
