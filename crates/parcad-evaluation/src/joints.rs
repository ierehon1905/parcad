//! How bodies that are put together by hand hold each other: halves cut along
//! a seam, halves on loose pins, a piece let into a pocket. Measured by the
//! kernel (`parcad-occt`'s `seam.rs` and `dropped_in.rs`), said here.

use crate::{print::up_name, round_mm, BodyFit};
use parcad_core::graph::Doc;
use parcad_core::pins::Pinned;
use parcad_occt::protocol::{DroppedInMeasured, JointMeasured};
use serde::Serialize;

/// What the plastic has to give before halves count as locked, mm: under it a
/// printed joint springs open in the hand.
const LOCKS_MM: f64 = 0.3;
/// Overlap that is the outlines' own noise, mm: `seam::NOISE_MM`.
const SLIDES_MM: f64 = 0.02;

/// Every joint made with `splitAt`'s `seam` or `pins`, or with `dropIn`. Never a door.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct JointsReport {
    /// `locks`, `goes together` where something else has to hold it, or
    /// `flagged` and how many do not.
    pub verdict: String,
    pub joints: Vec<JointFinding>,
}

/// How two bodies are put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinedBy {
    Seam,
    Pins,
    Pocket,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct JointFinding {
    /// What joins them, for a window's own words.
    #[schemars(skip)]
    pub by: JoinedBy,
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
        Self { by: JoinedBy::Seam, bodies: joint.bodies.clone(), locks: fix.is_none(), goes_together: joint.slides_in, what, fix }
    }
}

/// A pair of bodies, whichever way round it was measured.
fn pair<'a>(fits: &'a [BodyFit], a: &str, b: &str) -> Option<&'a BodyFit> {
    fits.iter().find(|fit| (fit.a == a && fit.b == b) || (fit.a == b && fit.b == a))
}

impl JointFinding {
    fn pinned(pinned: &Pinned, fits: &[BodyFit]) -> Self {
        let [under, over] = &pinned.bodies;
        let up = axis(pinned.up);
        let named = pinned.pins.iter().map(|pin| format!("`{pin}`")).collect::<Vec<_>>().join(", ");
        let beside: Vec<&BodyFit> = pinned.pins.iter().flat_map(|pin| pinned.bodies.iter().filter_map(|half| pair(fits, pin, half))).collect();
        let runs_into = beside.iter().find(|fit| fit.interference_mm3 > 0.0);
        let room = beside.iter().filter_map(|fit| fit.clearance_mm).fold(f64::INFINITY, f64::min);
        let (what, fix) = if pinned.pins.len() < pinned.count {
            (
                format!("`{under}` and `{over}` have holes for {} loose pins, and {} of them are returned", pinned.count, pinned.pins.len()),
                Some("return each pin as a body of its own: const [lower, upper, pinA, pinB] = shape.splitAt(150, { pins: 2 })".to_owned()),
            )
        } else if let Some(fit) = runs_into {
            (
                format!("`{}` and `{}` run into each other by {:.3} mm³, so the halves do not go together", fit.a, fit.b, fit.interference_mm3),
                Some("leave the pins and their holes as splitAt cut them, or move the halves and the pins alike".to_owned()),
            )
        } else {
            // Drawn pulled apart, the distance is no room.
            let room = if room < pinned.gap + 0.5 { format!(", {} mm of room round them", round_mm(room)) } else { String::new() };
            let turns = if pinned.count == 1 { ". One pin lets one half turn on the other: ask for 2 to stop it" } else { "" };
            (format!("{named} keep `{under}` and `{over}` in line{room}, and nothing holds them together along {up}{turns}"), None)
        };
        Self { by: JoinedBy::Pins, bodies: pinned.bodies.clone(), locks: fix.is_none(), goes_together: runs_into.is_none(), what, fix }
    }

    fn dropped(piece: &DroppedInMeasured) -> Self {
        let up = up_name(piece.up);
        let (what, fix) = if piece.blocked_mm3 > 0.0 {
            (
                format!("`{}` does not go into `{}`: {:.2} mm³ of `{}` is in its way along {up}", piece.piece, piece.host, piece.blocked_mm3, piece.host),
                Some("let the piece reach the face it drops in through, or give `up` the way its pocket opens".to_owned()),
            )
        } else {
            let room = piece.room_mm.map_or(String::new(), |mm| format!(", {} mm of room round it", round_mm(mm)));
            (format!("`{}` drops into `{}` against {up}{room}", piece.piece, piece.host), None)
        };
        Self { by: JoinedBy::Pocket, bodies: [piece.host.clone(), piece.piece.clone()], locks: fix.is_none(), goes_together: fix.is_none(), what, fix }
    }
}

impl JointsReport {
    pub fn of(doc: &Doc, seams: &[JointMeasured], dropped_in: &[DroppedInMeasured], fits: &[BodyFit]) -> Option<Self> {
        Self::from(seams, &doc.pinned(), dropped_in, fits)
    }

    fn from(seams: &[JointMeasured], pinned: &[Pinned], dropped_in: &[DroppedInMeasured], fits: &[BodyFit]) -> Option<Self> {
        let mut joints: Vec<JointFinding> = seams.iter().map(JointFinding::of).collect();
        joints.extend(pinned.iter().map(|pinned| JointFinding::pinned(pinned, fits)));
        joints.extend(dropped_in.iter().map(JointFinding::dropped));
        if joints.is_empty() {
            return None;
        }
        let loose = joints.iter().filter(|joint| !joint.locks).count();
        let verdict = match (loose, joints.len()) {
            (0, all) if all > seams.len() => {
                let held = if pinned.is_empty() { "a drop of glue, or a push fit once the gap is tuned, holds each piece in" } else { "glue holds them, or the weight above" };
                let locks = if seams.is_empty() { "" } else { "; the halves cut along a seam lock by themselves" };
                format!("goes together: tell the user {held}{locks}")
            }
            (0, _) => "locks: tell the user the halves push together with no glue and lift apart the way they went in; how much load the neck takes is not measured".to_owned(),
            (_, 1) if seams.is_empty() => "flagged: the joint does not go together".to_owned(),
            (_, 1) => "flagged: the joint does not lock".to_owned(),
            (loose, all) if all > seams.len() => format!("flagged: {loose} of {all} joints do not hold or go together"),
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

    fn seams(measured: &[JointMeasured]) -> Option<JointsReport> {
        JointsReport::from(measured, &[], &[], &[])
    }

    #[test]
    fn a_joint_says_whether_it_locks_and_what_was_measured() {
        let locked = seams(&[joint(2.9, true)]).unwrap();
        assert!(!locked.flagged() && locked.verdict.starts_with("locks"));
        assert!(locked.joints[0].what.contains("along x they catch after 0.374 mm"), "{}", locked.joints[0].what);
        let loose = seams(&[joint(2.9, true), joint(0.0, true)]).unwrap();
        assert_eq!(loose.verdict, "flagged: 1 of 2 joints do not lock");
        assert!(loose.joints[1].what.contains("`front` slides off along +x"), "{}", loose.joints[1].what);
        assert!(seams(&[joint(0.1, true)]).unwrap().joints[0].what.contains("gives 0.1 mm"));
        assert!(seams(&[joint(2.9, false)]).unwrap().flagged());
        assert!(seams(&[]).is_none());
    }

    #[test]
    fn pins_keep_halves_in_line_and_hold_nothing() {
        let pinned = |pins: &[&str], count| Pinned { bodies: ["lower".into(), "upper".into()], pins: pins.iter().map(|p| (*p).to_owned()).collect(), count, gap: 0.2, up: [0.0, 0.0, 1.0] };
        let two = JointsReport::from(&[], &[pinned(&["pinA", "pinB"], 2)], &[], &[]).unwrap();
        assert!(two.verdict.starts_with("goes together: tell the user glue holds them"), "{}", two.verdict);
        assert_eq!(two.joints[0].what, "`pinA`, `pinB` keep `lower` and `upper` in line, and nothing holds them together along z");
        let one = JointsReport::from(&[], &[pinned(&["pin"], 1)], &[], &[]).unwrap();
        assert!(one.joints[0].what.contains("lets one half turn"));
        let forgotten = JointsReport::from(&[], &[pinned(&["pinA"], 2)], &[], &[]).unwrap();
        assert!(forgotten.flagged() && forgotten.joints[0].what.ends_with("and 1 of them are returned"), "{}", forgotten.joints[0].what);
    }

    #[test]
    fn a_piece_says_whether_it_drops_in() {
        let piece = |blocked_mm3| DroppedInMeasured { host: "body".into(), piece: "coat".into(), up: [0.0, 0.0, 1.0], room_mm: Some(0.2), blocked_mm3 };
        let goes = JointsReport::from(&[], &[], &[piece(0.0)], &[]).unwrap();
        assert!(!goes.flagged());
        assert_eq!(goes.joints[0].what, "`coat` drops into `body` against +z, 0.2 mm of room round it");
        assert_eq!(JointsReport::from(&[], &[], &[piece(4.0)], &[]).unwrap().verdict, "flagged: the joint does not go together");
    }
}
