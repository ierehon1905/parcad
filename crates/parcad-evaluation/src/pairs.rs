//! Which body pairs a reply reads, so which the kernel measures exactly.

use parcad_core::graph::Doc;

use crate::NEAREST_PAIRS;

/// Which body pairs a build of `doc` measures exactly: the nearest
/// [`NEAREST_PAIRS`], the ones its checks read, and the nearest of each of
/// `bodies`, which a reply that names them lists. Every other pair is
/// bounded, and certainly clear.
pub fn pairs_exactly(doc: &Doc, bodies: &[String]) -> parcad_occt::Exactly {
    let names = doc.names();
    parcad_occt::Exactly {
        nearest: NEAREST_PAIRS,
        bodies: bodies.iter().flat_map(|name| names.under(name).unwrap_or_default()).map(str::to_owned).collect(),
        pairs: doc.checks.iter().flat_map(|check| check.pairs(&names)).collect(),
    }
}
