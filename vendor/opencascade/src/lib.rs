use thiserror::Error;

pub mod adhoc;
pub mod angle;
pub mod curve;
pub(crate) mod history;
pub mod inspect;
pub mod memory;
pub mod mesh;
pub mod primitives;
pub mod skin;
pub(crate) mod step;
pub mod surfacing;
pub mod sweep;
pub mod workplane;

#[derive(Error, Debug)]
pub enum Error {
    #[error("Failed to write STL file")]
    StlWriteFailed,
    #[error("Failed to read STEP file")]
    StepReadFailed,
    #[error("Failed to write STEP file")]
    StepWriteFailed,
    #[error("the STEP writer left {left} of {of} faces out, one of them near ({:.2}, {:.2}, {:.2})", near.x, near.y, near.z)]
    StepLeftFacesOut { left: usize, of: usize, near: glam::DVec3 },
}
