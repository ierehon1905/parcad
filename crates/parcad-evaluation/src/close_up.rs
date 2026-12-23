//! What a reply says about a picture of one place on the part.

use serde::Serialize;

/// What a close-up shows: measured on the built part, not repeated from the request.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct CloseUp {
    /// The tag whose faces it is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// The point in the middle of the picture, mm.
    pub center: [f64; 3],
    /// How much of the part the picture spans, mm.
    pub across_mm: f64,
    /// The sides of the part it is seen from: `right, front, above`.
    pub from: String,
    /// How many separate places the tag has, when this picture is of one of several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub one_of: Option<usize>,
    /// Present when the spot cannot be seen from the side asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<String>,
}

/// What a close-up with reference bodies says about them, in place of [`crate::REFERENCE_FRAMING`]: its frame is its own.
pub const REFERENCE_IN_CLOSE_UP: &str = "a reference body is see-through blue, drawn over the part where it is in front of it and \
                                         hidden where it is behind it";
