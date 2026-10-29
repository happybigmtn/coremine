//! Public-object travel and clipped layering; game owners supply disclosure and clocks.
mod card;
mod chip;
mod curve;
mod motion;
mod sprite;

pub use crate::rendering::card::{CardDetail, CardTurnGeometry};
pub use crate::rendering::chip::{rasterize_chip, ChipRaster, ChipSpec, ChipStyles};
pub use crate::rendering::curve::{
    AnnularSectors, CurveColors, CurveStroke, FilledEllipse, HalfCellSurface,
};
pub use crate::rendering::motion::{AnchorPath, Motion, MotionState};
pub use crate::rendering::sprite::{compose, Composition, DuplicateLayerKey, Sprite};
