//! Finds how things move from frame to frame. Then it removes noise along that motion, makes
//! frames in between, blurs along it or shows it, as a plugin for Revontulet.
//!
//! ```
//! use revontulet_api::Clip;
//! use revontulet_api::Result;
//! use revontulet_motion::DegrainSettings;
//! use revontulet_motion::MotionExt;
//! use revontulet_motion::MotionSearchSettings;
//!
//! fn cleaned(clip: Clip) -> Result<Clip> {
//!     let motion = clip.clone().find_motion(&MotionSearchSettings::default())?;
//!     clip.degrain(&motion, &DegrainSettings::default())
//! }
//! ```
//!
//! All of it works on the GPU, and on the CPU where there is none.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blocks;
mod camera;
mod frames;
#[cfg(test)]
mod joined;
mod motion;
mod motion_ext;
mod moved;
mod sealed;
mod search;
mod times;

pub use camera::Camera;
pub use camera::CameraCompensateSettings;
pub use camera::CameraEdges;
pub use camera::CameraMoves;
pub use camera::CameraSettings;
pub use camera::SteadySettings;
pub use motion::Motion;
pub use motion_ext::MotionExt;
pub use moved::CompensateSettings;
pub use moved::DegrainSettings;
pub use moved::InterpolateRate;
pub use moved::InterpolateSettings;
pub use moved::MotionBlurSettings;
pub use moved::MotionMaskKind;
pub use moved::MotionMaskSettings;
pub use moved::RebuildReason;
pub use moved::RebuildSettings;
pub use search::MotionPrecision;
pub use search::MotionRefineSettings;
pub use search::MotionSearchSettings;
