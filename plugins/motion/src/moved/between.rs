//! Making frames between others.
//!
//! Vectors are chosen for the moment of the new frame. Along them the blocks of both others are
//! moved to it and mixed.

mod interpolated;
mod mixer;
mod place;
mod rebuilt;
mod settings;
mod shaders;
mod timing;

pub(crate) use interpolated::interpolate;
pub(crate) use rebuilt::rebuild_frames;
pub use settings::InterpolateRate;
pub use settings::InterpolateSettings;
pub use settings::RebuildReason;
pub use settings::RebuildSettings;
