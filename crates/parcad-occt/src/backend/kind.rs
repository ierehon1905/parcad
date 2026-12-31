//! What a finished shape is, told without a look inside its solids where that is enough.

use anyhow::Result;
use opencascade::primitives::Shape;

/// What a finished shape is: faces around a volume, faces with no volume, or
/// a solid with loose faces beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Solid,
    Surface,
    Mixed,
}

pub fn kind_of(shape: &Shape) -> Result<Kind> {
    if shape.is_solids() {
        return Ok(Kind::Solid);
    }
    let census = shape.census().map_err(anyhow::Error::msg)?;
    Ok(if census.solids == 0 {
        Kind::Surface
    } else if census.loose_faces == 0 {
        Kind::Solid
    } else {
        Kind::Mixed
    })
}
