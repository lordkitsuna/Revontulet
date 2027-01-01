//! Non-local means, a denoiser: each sample becomes the average of nearby
//! samples whose surroundings look alike, in the same frame and the ones around
//! it. After "A non-local algorithm for image denoising" by Buades, Coll and
//! Morel, 2005.
//!
//! ```no_run
//! use revontulet_nl_means::NlMeansExt;
//! use revontulet_nl_means::NlMeansSettings;
//!
//! # fn denoise(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = NlMeansSettings::default();
//! settings.strength = 6.0;
//! let clean = clip.nl_means(&settings)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod band;
mod nl_means;
mod sealed;
mod settings;
mod shaders;

pub use nl_means::NlMeansExt;
pub use settings::NlMeansSettings;
pub use settings::NlMeansWeighting;
