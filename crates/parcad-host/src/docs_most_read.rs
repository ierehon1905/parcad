//! Which signatures ride in the contents of the `dsl` topic.

/// The entries the competitor bench's models fetched one by one after reading
/// the `dsl` contents, most first (96 trials, 2026-10-13): their signatures
/// ride in the contents, which saves the call when a signature was all it was.
/// `extrude` is here for its `on`: docs/PERCEPTION.md §53.
pub(crate) const MOST_READ: [&str; 11] = [
    "Shape.fillet",
    "cylinder",
    "box",
    "sphere",
    "extrude",
    "Shape.edges",
    "Shape.cut",
    "Shape.union",
    "EdgeSelection.fillet",
    "union",
    "EdgeSelection.expect",
];
