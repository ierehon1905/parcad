//! Selector-based piece selection (`Op::SelectBody` / `shape.piece(query)`).
//!
//! Replaces fragile raw index selection (`Op::Piece { index, of }`) with
//! geometric intent: pick one solid from a multi-piece compound by direction
//! (`at`), coordinate frame (`in`), relative volume (`size`), or proximity
//! (`nearest`).

use serde::{Deserialize, Serialize};

use crate::frame_ref::{direction_referenced_nodes, selector_frame_referenced_nodes};
use crate::graph::NodeId;
use crate::selectors::{DirectionRef, SelectorFrameRef};

/// Relative volume criterion for [`BodySelector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodySize {
    Largest,
    Smallest,
}

/// Geometric selector picking ONE solid from a multi-piece shape.
///
/// Multiple criteria refine the surviving candidates in deterministic order:
/// `at` (extremum along direction, scoped by `in`), then `nearest` (closest
/// centroid to point, local to `in`), then `size` (largest or smallest volume).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodySelector {
    /// Pick the piece furthest along this direction (`"+x"`, `"-z"`, `"top"`,
    /// `[x, y, z]`, or a frame axis). Cardinal directions are measured in `in`
    /// when provided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DirectionRef>,
    /// Optional coordinate frame scoping cardinal `at` directions and `nearest`
    /// coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "in")]
    pub in_frame: Option<SelectorFrameRef>,
    /// Pick the piece with the largest or smallest volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<BodySize>,
    /// Pick the piece whose centroid is nearest to `[x, y, z]` mm (world mm,
    /// or local to `in` when provided).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<[f64; 3]>,
}

impl BodySelector {
    pub fn validate(&self) -> Result<(), String> {
        if self.at.is_none() && self.size.is_none() && self.nearest.is_none() {
            return Err(
                "piece selector is empty: specify at, size (\"largest\" | \"smallest\"), or nearest ([x, y, z])"
                    .into(),
            );
        }
        if let Some(dir) = &self.at {
            dir.validate()?;
        }
        if let Some(frame) = &self.in_frame {
            frame.validate()?;
        }
        if let Some(pt) = &self.nearest {
            if !pt.iter().all(|n| n.is_finite()) {
                return Err("piece selector `nearest` must be three finite numbers [x, y, z]".into());
            }
        }
        Ok(())
    }

    /// Append every `NodeId` referenced by symbolic `FrameRef`s inside this selector.
    pub fn referenced_nodes(&self, out: &mut Vec<NodeId>) {
        if let Some(dir) = &self.at {
            direction_referenced_nodes(dir, out);
        }
        if let Some(frame) = &self.in_frame {
            selector_frame_referenced_nodes(frame, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_ref::FrameRef;
    use crate::selectors::AxisDirection;

    #[test]
    fn body_selector_round_trips_and_validates() {
        let sel: BodySelector = serde_json::from_value(serde_json::json!({
            "at": "+x",
            "size": "largest",
            "nearest": [10.0, 0.0, 5.0]
        }))
        .unwrap();
        assert!(sel.validate().is_ok());
        assert_eq!(sel.at, Some(DirectionRef::Cardinal(AxisDirection::PosX)));
        assert_eq!(sel.size, Some(BodySize::Largest));
        assert_eq!(sel.nearest, Some([10.0, 0.0, 5.0]));

        let empty: BodySelector = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(empty.validate().unwrap_err().contains("empty"));

        let sym = BodySelector {
            at: Some(DirectionRef::Cardinal(AxisDirection::PosZ)),
            in_frame: Some(SelectorFrameRef::Ref(Box::new(FrameRef::ShapeFrame { shape: 4 }))),
            size: None,
            nearest: None,
        };
        assert!(sym.validate().is_ok());
        let mut refs = Vec::new();
        sym.referenced_nodes(&mut refs);
        assert_eq!(refs, vec![4]);
    }
}
