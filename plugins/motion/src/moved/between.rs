//! Making frames between others.
//!
//! The motion is known for the blocks of both frames, but not for those of the new one, which
//! things pass halfway. So each block of the new frame tries the vectors of the blocks around
//! it, from both frames. It takes the one along which both frames are most alike. Then blocks try
//! the vectors of their neighbours, a few times over, so that they agree with each other.

mod candidates;
mod interpolated;
mod settings;
mod shaders;
mod timing;

pub(crate) use interpolated::interpolate;
pub use settings::InterpolateSettings;
pub use settings::NewRate;
