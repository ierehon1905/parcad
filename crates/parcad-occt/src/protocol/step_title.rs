//! What a STEP file is called, and what it says it describes.

use serde::{Deserialize, Serialize};

/// The two names a STEP file carries that its graph does not hold. Each body's
/// own name and colour come from the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTitle {
    /// The part: a one-solid part's body, or the assembly its bodies make.
    pub part: String,
    /// The file's name. Never its folder, which the file would carry to whoever it is sent to.
    pub file: String,
}

impl Default for StepTitle {
    fn default() -> Self {
        Self::of_file("part.step")
    }
}

impl StepTitle {
    /// A part called what its file is, without the extension.
    pub fn of_file(file: &str) -> Self {
        let part = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        Self { part: part.to_owned(), file: file.to_owned() }
    }
}
