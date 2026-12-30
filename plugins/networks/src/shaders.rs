//! Networks on the GPU.
//!
//! A picture with many planes has them in groups of four. The groups of a row are below each
//! other, so sample `x`, `y` of group `g` is at `x`, `y * groups + g`.

mod around;
mod ends;
mod layers;
mod stretch;

pub(crate) use ends::Ends;
pub(crate) use layers::LayerShaders;
pub(crate) use layers::PictureNeeds;
pub(crate) use layers::Pictures;
