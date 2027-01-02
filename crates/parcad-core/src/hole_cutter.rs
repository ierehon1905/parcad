//! The mark a hole helper leaves on the cutter it draws, `hole_cutter` of a graph's node.
//! docs/DEV_GOTCHAS.md, "A hole cutter that runs out of the part still cuts".

use serde::{Deserialize, Serialize};

/// A hole helper's own cutter, drawn along Z with the hole below it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HoleCutter {
    /// The call that drew it, `holeFor("M6", 12)`, for a message to name.
    pub call: String,
    /// How much of its top is there only to cross the face it enters, mm.
    pub overshoot: f64,
}
