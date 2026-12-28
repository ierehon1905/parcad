//! `bucket.rs` in a build that has no storage to send to: a person's own computer, and a page.

use crate::tenant::Tenant;

/// None can be made here.
#[derive(Debug)]
pub enum Bucket {}

impl Bucket {
    pub async fn doors_moved(&self) {
        match *self {}
    }

    pub fn takes_saves(&self) -> Result<(), String> {
        match *self {}
    }
}

pub struct Before;

pub async fn before_a_call(_: &Tenant, _: &str) -> Before {
    Before
}

pub async fn caught_up(_: &Tenant) {}

pub fn send_soon(_: &Tenant) {}

pub async fn before(_: &Tenant) -> Before {
    Before
}

impl Before {
    pub async fn settled(self) -> Result<(), String> {
        Ok(())
    }
}
