//! Loose pins that keep the two sides of a flat cut in line. The script says
//! how many and how large; where they stand is found on the solid the kernel
//! cuts (`parcad-occt`'s `room.rs`), so all of it agrees by being asked once.
//!
//! docs/ARCHITECTURE.md, "Pins, numbers and pieces that drop in".

use nalgebra::{Matrix3, Rotation3, Unit, Vector3};
use serde::{Deserialize, Serialize};

use crate::graph::{Doc, NodeId, Op, V3};
use crate::section::{resolve, Section, SectionEntry};

/// More than this is a pattern of holes, which a script draws itself.
pub const MOST_PINS: usize = 12;
/// How much shorter a pin is than the two holes it stands in, at each end, mm: room for glue.
pub const END_ROOM_MM: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pins {
    pub count: usize,
    /// Across the flats of the ready eight-sided pin, mm; what the cut face takes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<f64>,
    /// How far each pin goes into each side, mm; twice as deep as wide where it fits when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deep: Option<f64>,
    /// The script's own outline about [0, 0] in place of the eight-sided one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<SectionEntry>>,
    /// Room left all round each pin, mm.
    pub gap: f64,
    /// The way the outline's y points, square to the cut: up as a pin prints,
    /// lying down, so its layers run along it.
    pub lying: V3,
}

impl Pins {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MOST_PINS).contains(&self.count) {
            return Err(format!("asks for {} pins; give 1 to {MOST_PINS}, or cut the holes of a larger pattern in the script", self.count));
        }
        for (name, size) in [("across", self.across), ("deep", self.deep)] {
            if let Some(size) = size.filter(|size| !(size.is_finite() && *size > 0.0)) {
                return Err(format!("has pins whose `{name}` is {size} mm, and a size is above zero"));
            }
        }
        if !(self.gap.is_finite() && self.gap >= 0.0) {
            return Err(format!("leaves {} mm round its pins; give 0 or more, usually 0.2", self.gap));
        }
        Ok(())
    }

    /// The pin's outline about [0, 0]: the script's own, or eight sides
    /// `across` the flats, which lie on a bed and need no support.
    pub fn section(&self, across: f64) -> Result<Section, String> {
        if let Some(outline) = &self.outline {
            return resolve(outline, "a pin's outline");
        }
        let half = across / 2.0;
        let side = half * (std::f64::consts::PI / 8.0).tan();
        let corners = [[half, -side], [half, side], [side, half], [-side, half], [-half, side], [-half, -side], [-side, -half], [side, -half]];
        resolve(&corners.map(SectionEntry::Point), "a pin's outline")
    }
}

/// A flat cut whose sides are kept in line by loose pins, and which bodies are which.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinned {
    /// The body under the cut, then the one over it.
    pub bodies: [String; 2],
    /// The bodies that are the pins, in their order; short of `count` where some are not returned.
    pub pins: Vec<String>,
    pub count: usize,
    /// The room asked for round each pin, mm.
    pub gap: f64,
    /// Unit vector out of the plane.
    pub up: [f64; 3],
}

/// How a body was moved, turned and mirrored since an op it came through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moved {
    turned: Matrix3<f64>,
    shifted: Vector3<f64>,
}

impl Moved {
    const NOT: Self = Self { turned: Matrix3::new(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0), shifted: Vector3::new(0.0, 0.0, 0.0) };

    /// This after `op`; `None` when the op is no plain move.
    fn after(self, op: &Op) -> Option<Self> {
        let of = |v: &V3| Vector3::new(v.x, v.y, v.z);
        let turned = match op {
            Op::Translate { by, .. } => return Some(Self { shifted: self.shifted + self.turned * of(by), ..self }),
            Op::Rotate { axis, degrees, .. } => Rotation3::from_axis_angle(&Unit::try_new(of(axis), 1e-12)?, degrees.to_radians()).into_inner(),
            Op::Mirror { normal, .. } => {
                let n = Unit::try_new(of(normal), 1e-12)?.into_inner();
                Matrix3::identity() - 2.0 * n * n.transpose()
            }
            Op::Scale { .. } | Op::Place { .. } => return None,
            _ => return Some(self),
        };
        Some(Self { turned: self.turned * turned, ..self })
    }

    /// Whether two bodies moved so are still as they were to each other.
    fn alike(&self, other: &Self) -> bool {
        (self.turned - other.turned).amax() < 1e-9 && (self.shifted - other.shifted).amax() < 1e-6
    }

    /// The shift, when that is all it is.
    pub(crate) fn only_shifted(&self) -> Option<V3> {
        (self.turned == Self::NOT.turned).then(|| V3::new(self.shifted.x, self.shifted.y, self.shifted.z))
    }

    /// The unit vector `way`, +z when absent, as the body now stands.
    fn way(&self, way: Option<V3>) -> [f64; 3] {
        let way = way.map_or(Vector3::z(), |v| Vector3::new(v.x, v.y, v.z));
        (self.turned * way.normalize()).into()
    }
}

/// What tells one pinned cut from another.
#[derive(PartialEq)]
struct Cut<'a> {
    child: NodeId,
    level: f64,
    up: Option<V3>,
    pins: &'a Pins,
}

impl Doc {
    /// Every pair of bodies that keep the two sides of a cut with pins.
    pub fn pinned(&self) -> Vec<Pinned> {
        let Some(bodies) = self.bodies() else { return Vec::new() };
        if !self.nodes.iter().any(|node| matches!(node.op, Op::SplitAt { pins: Some(_), .. })) {
            return Vec::new();
        }
        let mut under = Vec::new();
        let mut over_it = Vec::new();
        let mut loose = Vec::new();
        for body in bodies.iter().filter(|body| body.printed()) {
            for (op, moved) in self.came_through(body.child) {
                match op {
                    Op::SplitAt { child, level, over, up, pins: Some(pins), .. } => {
                        let cut = Cut { child: *child, level: *level, up: *up, pins };
                        if *over { &mut over_it } else { &mut under }.push((cut, &body.name, moved));
                    }
                    Op::Pin { child, level, up, pins, index } => {
                        loose.push((Cut { child: *child, level: *level, up: *up, pins }, *index, &body.name));
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for (cut, below, moved) in &under {
            for (_, above, _) in over_it.iter().filter(|(other, above, _)| other == cut && above != below) {
                let mut pins: Vec<(usize, &String)> = loose.iter().filter(|(other, ..)| other == cut).map(|(_, index, name)| (*index, *name)).collect();
                pins.sort();
                pins.dedup_by_key(|(index, _)| *index);
                out.push(Pinned {
                    bodies: [(*below).clone(), (*above).clone()],
                    pins: pins.into_iter().map(|(_, name)| name.clone()).collect(),
                    count: cut.pins.count,
                    gap: cut.pins.gap,
                    up: moved.unwrap_or(Moved::NOT).way(cut.up),
                });
            }
        }
        out
    }

    /// The ops a body came through, nearest it first, each with how the
    /// body was moved since: `None` when it was scaled or placed too. What a body was cut with, and a mark on it, is no part of the way.
    pub(crate) fn came_through(&self, root: NodeId) -> Vec<(&Op, Option<Moved>)> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(root, Some(Moved::NOT))];
        while let Some((id, by)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else { continue };
            if !seen.insert(id) {
                continue;
            }
            out.push((&node.op, by));
            let below = by.and_then(|by| by.after(&node.op));
            let children = match &node.op {
                Op::Difference { base, .. } => vec![*base],
                Op::Mark { child, .. } => vec![*child],
                _ => self.geometry_children_of(id).unwrap_or_default(),
            };
            stack.extend(children.into_iter().map(|child| (child, below)));
        }
        out
    }
}

/// A body let into another's pocket with room round it: a colour that drops in.
#[derive(Debug, Clone, PartialEq)]
pub struct DroppedIn {
    pub host: String,
    pub piece: String,
    /// Unit vector: the way the piece comes out again.
    pub up: [f64; 3],
}

impl Doc {
    /// Every body stepped in from its walls whose pocket another body was cut
    /// with, where the two were moved alike since: apart, there is nothing to measure.
    pub fn dropped_in(&self) -> Vec<DroppedIn> {
        let Some(bodies) = self.bodies() else { return Vec::new() };
        if !self.nodes.iter().any(|node| matches!(node.op, Op::StepIn { .. })) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for piece in bodies.iter().filter(|body| body.printed()) {
            let stepped = self.came_through(piece.child).into_iter().find_map(|(op, moved)| match op {
                Op::StepIn { child, up, .. } => Some((*child, *up, moved)),
                _ => None,
            });
            let Some((drawn, up, Some(moved))) = stepped else { continue };
            let pocket = |tool: &NodeId| matches!(self.nodes.get(*tool).map(|node| &node.op), Some(Op::PocketFor { child, .. }) if *child == drawn);
            let cut_for_it = |(op, by): &(&Op, Option<Moved>)| {
                by.is_some_and(|by| by.alike(&moved)) && matches!(op, Op::Difference { tools, .. } if tools.iter().any(pocket))
            };
            let host = bodies.iter().find(|body| body.name != piece.name && self.came_through(body.child).iter().any(cut_for_it));
            if let Some(host) = host {
                out.push(DroppedIn { host: host.name.clone(), piece: piece.name.clone(), up: moved.way(up) });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plate with a pocket and the piece let into it, each then moved by the ops given.
    fn let_in(body: &[serde_json::Value], coat: &[serde_json::Value]) -> Vec<DroppedIn> {
        let mut nodes = vec![
            serde_json::json!({ "op": "cuboid", "size": { "x": 40, "y": 40, "z": 10 } }),
            serde_json::json!({ "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }),
            serde_json::json!({ "op": "pocket_for", "child": 1 }),
            serde_json::json!({ "op": "difference", "base": 0, "tools": [2], "blend": 0.0 }),
            serde_json::json!({ "op": "step_in", "child": 1, "gap": 0.2 }),
        ];
        let mut named = Vec::new();
        for (name, from, moves) in [("body", 3, body), ("coat", 4, coat)] {
            let mut at = from;
            for step in moves {
                let mut step = step.clone();
                step["child"] = at.into();
                nodes.push(step);
                at = nodes.len() - 1;
            }
            named.push(serde_json::json!({ "name": name, "child": at }));
        }
        nodes.push(serde_json::json!({ "op": "bodies", "bodies": named }));
        let root = nodes.len() - 1;
        let doc: Doc = serde_json::from_value(serde_json::json!({ "units": "mm", "nodes": nodes, "root": root })).unwrap();
        doc.dropped_in()
    }

    #[test]
    fn a_piece_comes_out_the_way_its_pocket_opens_once_both_are_turned() {
        let shift = |x: f64| serde_json::json!({ "op": "translate", "by": { "x": x, "y": 0, "z": 0 } });
        let turn = serde_json::json!({ "op": "rotate", "axis": { "x": 1, "y": 0, "z": 0 }, "degrees": 90 });
        let up = |found: &[DroppedIn]| found[0].up.map(|c| c.round() as i32);
        assert_eq!(up(&let_in(&[], &[])), [0, 0, 1]);
        let turned = [shift(5.0), turn.clone()];
        assert_eq!(up(&let_in(&turned, &turned)), [0, -1, 0]);
        assert!(let_in(&[], &[shift(60.0)]).is_empty(), "drawn apart");
        assert!(let_in(&[turn.clone(), shift(5.0)], &[shift(5.0)]).is_empty(), "one turned alone");
    }
}
