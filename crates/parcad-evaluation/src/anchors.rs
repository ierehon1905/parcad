//! What the reply says of each frame a part names, measured on the built body.

use crate::{round_mm, round_point};
use serde::Serialize;

/// A frame the script named on a shape, where the built part has it.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct AnchorReport {
    pub name: String,
    /// The named body it is on and was measured against; absent for a part in one shape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub origin: [f64; 3],
    pub z: [f64; 3],
    /// How far the origin is from the body's surface, never negative: 0 on it.
    pub off_surface_mm: f64,
    /// Which side of the surface the origin is on when it is off it: `air`,
    /// or `material` for one buried inside the body.
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub side: Option<&'static str>,
    /// For an origin on the surface, which way z goes: `out of the body`,
    /// as an anchor's z should, or `into the body`, a frame turned over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub z_points: Option<&'static str>,
}

impl AnchorReport {
    pub fn of(a: &parcad_occt::AnchorMeasured) -> Self {
        let off = round_mm(a.signed_mm.abs());
        Self {
            name: a.name.clone(),
            body: a.body.clone(),
            origin: round_point(a.origin),
            z: round_point(a.z),
            off_surface_mm: off,
            side: (off > 0.0).then_some(if a.signed_mm < 0.0 { "material" } else { "air" }),
            z_points: a.z_out.map(|out| if out { "out of the body" } else { "into the body" }),
        }
    }
}
