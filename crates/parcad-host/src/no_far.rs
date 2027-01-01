//! `far.rs` in a build that no server is made of.

use crate::limits::{Gate, Slot};
use std::sync::Arc;
use std::time::Instant;

/// None can be made here.
#[derive(Debug)]
pub enum Far {}

impl Far {
    pub(crate) async fn or_here(self: &Arc<Self>, _: &Gate, _: Instant) -> Option<(Slot, bool)> {
        match **self {}
    }

    pub(crate) fn running<T>(self: &Arc<Self>, _: Arc<Gate>, _: impl FnOnce() -> T) -> T {
        match **self {}
    }
}
