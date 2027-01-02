//! Networks on the GPU.
//!
//! A picture with many planes has them in groups of four. The groups of a row are below each
//! other, so sample `x`, `y` of group `g` is at `x`, `y * groups + g`.

mod around;
mod attention;
mod direct;
mod ends;
mod layers;
mod mean;
mod normalize;
mod operations;
mod products;

pub(crate) use ends::Ends;
#[cfg(test)]
pub(crate) use layers::PictureNeeds;
pub(crate) use operations::OperationShaders;
pub(crate) use operations::needs;
