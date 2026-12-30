//! Making frames between others.
//!
//! Vectors are chosen for the moment of the new frame. Along them the blocks of both others are
//! moved to it and mixed.

mod interpolated;
mod settings;
mod shaders;
mod timing;

pub(crate) use interpolated::interpolate;
pub use settings::InterpolateSettings;
pub use settings::NewRate;
