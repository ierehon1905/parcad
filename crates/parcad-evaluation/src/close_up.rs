//! What a reply says about a picture of one place on the part, and about a cut one.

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
    /// The bodies drawn, when the others were left out because they hide the spot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<String>>,
    /// Present when the spot cannot be seen from the side asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<String>,
}

/// What a close-up with reference bodies says about them, in place of [`crate::REFERENCE_FRAMING`]: its frame is its own.
pub const REFERENCE_IN_CLOSE_UP: &str = "a reference body is see-through blue, drawn over the part where it is in front of it and \
                                         hidden where it is behind it";

/// The plane a view was cut on, and how much of the picture it opened.
///
/// Every field is what happened rather than what was asked for. `at_mm` and
/// `keep` are resolved — a request that named neither still gets told which
/// plane it got — and `cut_fraction` is the one that matters: a plane clear of
/// the material, or one this view looks along, produces a perfectly ordinary
/// picture, and a caller with no number to check would read it as a solid part.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SectionCut {
    /// `x`, `y` or `z`.
    pub axis: String,
    /// Where the plane sits on that axis, mm.
    pub at_mm: f64,
    /// Which side survived: `below` or `above`.
    pub keep: String,
    /// Share of the drawn part that is cut face, 0 to 1. Zero means this view
    /// shows no cut: either the plane missed the material, or the view looks
    /// along the plane instead of at it.
    pub cut_fraction: f64,
    /// Each body cut in this picture, the largest first, and its colour there unless `regions` colours the picture; absent when only one is cut.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub bodies: Vec<String>,
}
