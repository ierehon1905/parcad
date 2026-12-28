//! What a server has to do with a spare (docs/HOSTING.md, "A spare"): it has one, it is one, or neither.

use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Spare {
    /// The one that takes builds this server has no place for.
    pub far: Option<Arc<crate::far::Far>>,
    /// Whether this server is one, awake while another cannot be reached or has no place.
    pub stands_in: bool,
    /// On a spare, what it takes such builds with.
    pub takes_builds: Option<Key>,
}

/// What the spare opens to. It never prints.
#[cfg_attr(not(feature = "bucket"), allow(dead_code))]
#[derive(Clone)]
pub struct Key(pub(crate) Arc<str>);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key")
    }
}
