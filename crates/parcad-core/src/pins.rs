//! Loose pins that keep the two sides of a flat cut in line. The script says
//! how many and how large; where they stand is found on the solid the kernel
//! cuts (`parcad-occt`'s `room.rs`), so all of it agrees by being asked once.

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
            for (op, _) in self.came_through(body.child) {
                match op {
                    Op::SplitAt { child, level, over, up, pins: Some(pins), .. } => {
                        let cut = Cut { child: *child, level: *level, up: *up, pins };
                        if *over { &mut over_it } else { &mut under }.push((cut, &body.name));
                    }
                    Op::Pin { child, level, up, pins, index } => {
                        loose.push((Cut { child: *child, level: *level, up: *up, pins }, *index, &body.name));
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for (cut, below) in &under {
            for (_, above) in over_it.iter().filter(|(other, above)| other == cut && above != below) {
                let mut pins: Vec<(usize, &String)> = loose.iter().filter(|(other, ..)| other == cut).map(|(_, index, name)| (*index, *name)).collect();
                pins.sort();
                pins.dedup_by_key(|(index, _)| *index);
                let up = cut.up.map_or([0.0, 0.0, 1.0], |v| [v.x, v.y, v.z]);
                let length = up.iter().map(|c| c * c).sum::<f64>().sqrt();
                out.push(Pinned {
                    bodies: [(*below).clone(), (*above).clone()],
                    pins: pins.into_iter().map(|(_, name)| name.clone()).collect(),
                    count: cut.pins.count,
                    gap: cut.pins.gap,
                    up: up.map(|c| c / length),
                });
            }
        }
        out
    }

    /// The ops a body came through, nearest it first, each with how far the
    /// body was moved since: `None` when it was turned, mirrored or scaled
    /// too. What a body was cut with, and a mark on it, is no part of the way.
    pub(crate) fn came_through(&self, root: NodeId) -> Vec<(&Op, Option<V3>)> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(root, Some(V3::new(0.0, 0.0, 0.0)))];
        while let Some((id, by)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else { continue };
            if !seen.insert(id) {
                continue;
            }
            out.push((&node.op, by));
            let below = match &node.op {
                Op::Translate { by: step, .. } => by.map(|b| V3::new(b.x + step.x, b.y + step.y, b.z + step.z)),
                Op::Rotate { .. } | Op::Mirror { .. } | Op::Scale { .. } | Op::Place { .. } => None,
                _ => by,
            };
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
    /// Every body stepped in from its walls whose pocket another body was cut with.
    pub fn dropped_in(&self) -> Vec<DroppedIn> {
        let Some(bodies) = self.bodies() else { return Vec::new() };
        if !self.nodes.iter().any(|node| matches!(node.op, Op::StepIn { .. })) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for piece in bodies.iter().filter(|body| body.printed()) {
            let stepped = self.came_through(piece.child).into_iter().find_map(|(op, _)| match op {
                Op::StepIn { child, up, .. } => Some((*child, up.map_or([0.0, 0.0, 1.0], |v| [v.x, v.y, v.z]))),
                _ => None,
            });
            let Some((drawn, up)) = stepped else { continue };
            let pocket = |tool: &NodeId| matches!(self.nodes.get(*tool).map(|node| &node.op), Some(Op::PocketFor { child, .. }) if *child == drawn);
            let is_host = |body: &&crate::graph::NamedBody| {
                body.name != piece.name
                    && self.came_through(body.child).iter().any(|(op, _)| matches!(op, Op::Difference { tools, .. } if tools.iter().any(pocket)))
            };
            if let Some(host) = bodies.iter().find(is_host) {
                let length = up.iter().map(|c| c * c).sum::<f64>().sqrt();
                out.push(DroppedIn { host: host.name.clone(), piece: piece.name.clone(), up: up.map(|c| c / length) });
            }
        }
        out
    }
}
