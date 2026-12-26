//! How fine a mesh is made, by what it is for.

use super::MEASURING_DEFLECTION_MAX_MM;
use serde::{Deserialize, Serialize};

/// What a reply's mesh is for, which sets how fine it is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshFor {
    /// Drawn in a window, where it is zoomed into, or written to STL or 3MF:
    /// at the request's `deflection`.
    #[default]
    Showing,
    /// Seen whole at a known size, or only measured: a reply's numbers and
    /// views, the chat viewer, a STEP export's figures. [`MeshFor::deflection`]
    /// for a body with a free-form face, the shown deflection for one of
    /// planes, cylinders, cones, spheres and tori. docs/DEV_GOTCHAS.md, "A part
    /// seen whole is meshed to its size".
    Overview,
    /// Drawn in place of an overview too heavy for a chat's reply: every body
    /// meshed afresh to [`GLANCE_OF_DIAGONAL`] of its size, so a build's own
    /// finer mesh is not what comes back. Never kept, and never measured from.
    Glance,
}

/// The deflection a [`MeshFor::Glance`] mesh is asked for, of the body's diagonal: about a pixel in a pane.
const GLANCE_OF_DIAGONAL: f64 = 0.001;
/// The coarsest one is asked for, in mm.
const GLANCE_MAX_MM: f64 = 0.5;

impl MeshFor {
    pub fn is_showing(&self) -> bool {
        *self == MeshFor::Showing
    }

    /// The deflection a free-form body of this diagonal is meshed at, in
    /// mm, no finer than `shown`. An overview mesh is a five-thousandth of
    /// the diagonal, to the micron below, up to [`MEASURING_DEFLECTION_MAX_MM`].
    pub fn deflection(self, shown: f64, diagonal_mm: Option<f64>) -> f64 {
        match (self, diagonal_mm) {
            (MeshFor::Overview, Some(diagonal)) if diagonal.is_finite() => {
                ((diagonal / 5.0).floor() / 1000.0).clamp(shown, MEASURING_DEFLECTION_MAX_MM.max(shown))
            }
            (MeshFor::Glance, Some(diagonal)) if diagonal.is_finite() => (diagonal * GLANCE_OF_DIAGONAL).clamp(shown, GLANCE_MAX_MM.max(shown)),
            _ => shown,
        }
    }
}
