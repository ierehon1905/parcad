//! Whether the halves of a part cut along a seam hold each other: measured by
//! the kernel (`parcad-occt`'s `seam.rs`), said here.

use crate::{print::up_name, round_mm};
use parcad_occt::protocol::JointMeasured;
use serde::Serialize;

/// What the plastic has to give before halves count as locked, mm: under it a
/// printed joint springs open in the hand.
const LOCKS_MM: f64 = 0.3;
/// Overlap that is the outlines' own noise, mm: `seam::NOISE_MM`.
const SLIDES_MM: f64 = 0.02;

/// Every joint cut with `splitAt`'s `seam`. Never a door.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct JointsReport {
    /// `locks`, or `flagged` and how many do not.
    pub verdict: String,
    pub joints: Vec<JointFinding>,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct JointFinding {
    /// The two bodies, for a window to light; `what` names them.
    #[schemars(skip)]
    pub bodies: [String; 2],
    #[schemars(skip)]
    pub locks: bool,
    /// Whether one half goes into the other at all.
    #[schemars(skip)]
    pub goes_together: bool,
    /// The joint in one sentence, with its measurements.
    pub what: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

fn axis(v: [f64; 3]) -> String {
    up_name(v).trim_start_matches(['+', '-']).to_owned()
}

impl JointFinding {
    fn of(joint: &JointMeasured) -> Self {
        let [a, b] = &joint.bodies;
        let (up, depth, loosest) = (axis(joint.up), axis(joint.depth), up_name(joint.loosest));
        let gives = round_mm(joint.gives_mm);
        let (what, fix) = if !joint.slides_in {
            (
                format!("`{a}` and `{b}` cannot be put together: they overlap when one is slid into the other along {depth}"),
                Some("draw what is on the seam before splitAt, or keep what is added after it clear of the seam".to_owned()),
            )
        } else if joint.gives_mm < LOCKS_MM {
            let what = if joint.gives_mm <= SLIDES_MM {
                format!("`{a}` and `{b}` do not lock: `{b}` slides off along {loosest}, and nothing on the seam catches it")
            } else {
                format!("`{a}` and `{b}` hardly lock: pulled along {loosest} they come free once the plastic gives {gives} mm")
            };
            (what, Some("make the part of the seam that reaches out wider past its neck, or use seam: \"puzzle\"; if glue or screws hold it, tell the user it needs them".to_owned()))
        } else {
            let after = joint.catches_mm.map(|mm| format!("pulled apart along {up} they catch after {} mm, and ", round_mm(mm))).unwrap_or_default();
            (
                format!(
                    "`{a}` and `{b}` lock: {after}no pull in the plane of the seam frees them until the plastic gives {gives} mm. One drops into the other along {depth}, {} mm of room between them",
                    round_mm(joint.gap_mm)
                ),
                None,
            )
        };
        Self { bodies: joint.bodies.clone(), locks: fix.is_none(), goes_together: joint.slides_in, what, fix }
    }
}

impl JointsReport {
    pub fn of(measured: &[JointMeasured]) -> Option<Self> {
        if measured.is_empty() {
            return None;
        }
        let joints: Vec<JointFinding> = measured.iter().map(JointFinding::of).collect();
        let loose = joints.iter().filter(|joint| !joint.locks).count();
        let verdict = match (loose, joints.len()) {
            (0, _) => "locks: tell the user the halves push together with no glue and lift apart the way they went in; how much load the neck takes is not measured".to_owned(),
            (_, 1) => "flagged: the joint does not lock".to_owned(),
            (loose, all) => format!("flagged: {loose} of {all} joints do not lock"),
        };
        Some(Self { verdict, joints })
    }

    pub fn flagged(&self) -> bool {
        self.joints.iter().any(|joint| !joint.locks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joint(gives_mm: f64, slides_in: bool) -> JointMeasured {
        JointMeasured {
            bodies: ["rear".into(), "front".into()],
            up: [1.0, 0.0, 0.0],
            depth: [0.0, 0.0, 1.0],
            gap_mm: 0.2,
            gives_mm,
            loosest: [1.0, 0.0, 0.0],
            catches_mm: (gives_mm > 0.0).then_some(0.374),
            slides_in,
        }
    }

    #[test]
    fn a_joint_says_whether_it_locks_and_what_was_measured() {
        let locked = JointsReport::of(&[joint(2.9, true)]).unwrap();
        assert!(!locked.flagged() && locked.verdict.starts_with("locks"));
        assert!(locked.joints[0].what.contains("along x they catch after 0.374 mm"), "{}", locked.joints[0].what);
        let loose = JointsReport::of(&[joint(2.9, true), joint(0.0, true)]).unwrap();
        assert_eq!(loose.verdict, "flagged: 1 of 2 joints do not lock");
        assert!(loose.joints[1].what.contains("`front` slides off along +x"), "{}", loose.joints[1].what);
        assert!(JointsReport::of(&[joint(0.1, true)]).unwrap().joints[0].what.contains("gives 0.1 mm"));
        assert!(JointsReport::of(&[joint(2.9, false)]).unwrap().flagged());
        assert!(JointsReport::of(&[]).is_none());
    }
}
